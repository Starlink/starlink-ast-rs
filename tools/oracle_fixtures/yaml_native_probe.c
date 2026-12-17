/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* yaml_native_probe -- write Objects through a YamlChan in the NATIVE
 * encoding, and read NATIVE documents, with the C library, for the oracle
 * of crates/starlink-ast/tests/yamlchan_native_oracle/.
 *
 *   ./yaml_native_probe --list
 *   ./yaml_native_probe --dump <directory> <name>...
 *   ./yaml_native_probe --case <cases.txt> <case> <inputs> <directory>
 *
 * --list prints the name of each Object the probe builds, one to a line.
 *
 * --dump writes each named Object the probe builds as <name>.native in the
 * directory, as a default Channel writes it.
 *
 * --case runs one row of cases.txt (the oracle's README gives the form of a
 * row).  For a "write" row the Object is read from <inputs>/<case>.native
 * with a default Channel and written through a YamlChan whose YamlEncoding
 * is NATIVE and whose Full is the row's, with a sink function that records
 * each line.  The probe writes to the directory:
 *
 *   <case>.yaml              the lines written, each followed by a newline;
 *   <case>.readback.native   what a YamlChan with YamlEncoding unset reads
 *                            back from them, as a default Channel writes it.
 *
 * When the probe builds an Object of the case's name, it also writes that
 * Object, and fails unless the two writes give the same lines: the Native
 * file in <inputs> must carry everything C writes.
 * A write that fails or does not give one Object, a second write that
 * differs from the first, a write that changes the Object's Native dump, a
 * read back that fails, does not leave YamlEncoding set to NATIVE, or gives
 * an Object whose dump differs from the Object written, is a C defect: the
 * probe prints it on standard error and exits 3.
 *
 * A "write-read-error" row is a write row whose Object C writes but cannot
 * read back.  The Object is the one the probe builds of the case's name,
 * since a Channel cannot read its Native dump in <inputs> either, and the
 * probe writes <case>.yaml and, in place of <case>.readback.native,
 *
 *   <case>.readback.error    the error of the read back, in the form of a
 *                            document case's <case>.error below.
 *
 * Such a row whose read back succeeds is a tooling failure.
 *
 * For a "doc", "doc-native" or "doc-asdf" row the document is
 * docs/<case>.yaml beside cases.txt, read by a YamlChan whose YamlEncoding
 * is unset, NATIVE or ASDF in turn.  The probe writes to the directory:
 *
 *   <case>.readback.native   the Object read, as a default Channel writes
 *                            it, or
 *   <case>.error             the error of the read: the C name of the error
 *                            code on its first line, then each message the
 *                            error reporting receives, one to a line, or
 *   <case>.none              an empty file, when the read gives no Object
 *                            and no error;
 *   <case>.encoding          the YamlChan's YamlEncoding after the read,
 *                            "unset" when it is not set;
 *   <case>.warnings          the texts astWarnings returns after the read,
 *                            the value of Warning_1, then of Warning_2, and
 *                            so on, each followed by a newline, written
 *                            only when there is at least one.
 *
 * A "doc-reads" row is a document, such as a stream of several documents,
 * read with YamlEncoding unset by three successive astRead calls on one
 * YamlChan, the error of each read being cleared before the next.  For
 * the n-th read, counting from 1, the probe writes the files of a
 * document case above with <case>.read<n> in place of <case>, except
 * <case>.encoding, which it writes once, after the last read.
 *
 * Every document is given to the YamlChan by a source function, so that no
 * file name reaches an error message.  The outcome is printed as
 * "OUTCOME <case> yaml|object|error|none", with <case>.read<n> in place of
 * <case> for each read of a "doc-reads" row.  The probe exits 2 when a file
 * cannot be read or written, and when an error has more messages, or a
 * longer message, than it can hold, or a code its table of names lacks.
 *
 * recapture_yamlchan_native_oracle.sh runs --dump and --case.
 */
#include <float.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ast.h"

/* ------------------------------------------------------------------------
 * Error capture.
 * ---------------------------------------------------------------------- */

#define MAXMSG 16

/* The number of successive reads of a "doc-reads" case. */
#define DOC_READS 3
static char messages[ MAXMSG ][ 1024 ];
static int nmsg;
static int nreceived;

static void capture_err( int status_value, const char *message ) {
   (void) status_value;
   nreceived++;
   if( nreceived == 1 && !strncmp( message, "AST: Error", 10 ) ) return;
   if( nmsg >= MAXMSG ) {
      fprintf( stderr, "yaml_native_probe: more than %d error messages\n",
               MAXMSG );
      exit( 2 );
   }
   if( strlen( message ) >= sizeof messages[ 0 ] ) {
      fprintf( stderr, "yaml_native_probe: error message longer than %zu "
               "characters\n", sizeof messages[ 0 ] - 1 );
      exit( 2 );
   }
   snprintf( messages[ nmsg++ ], sizeof messages[ 0 ], "%s", message );
}

static void reset_err( void ) {
   nmsg = 0;
   nreceived = 0;
}

static const struct {
   const char *name;
   int code;
} codes[] = {
   { "AST__BADAT", AST__BADAT },
   { "AST__BADIN", AST__BADIN },
   { "AST__BADTYP", AST__BADTYP },
   { "AST__BASDF", AST__BASDF },
   { "AST__BYAML", AST__BYAML },
   { "AST__INTER", AST__INTER },
   { "AST__KYCIR", AST__KYCIR },
   { "AST__LDERR", AST__LDERR },
   { "AST__LYAML", AST__LYAML },
   { "AST__MPKER", AST__MPKER },
   { "AST__NOMEM", AST__NOMEM },
   { "AST__NOTMP", AST__NOTMP },
   { "AST__NOYAML", AST__NOYAML },
   { "AST__OBJIN", AST__OBJIN },
   { "AST__OCLUK", AST__OCLUK },
   { "AST__RDERR", AST__RDERR },
   { "AST__YAML", AST__YAML },
};

static void print_code( FILE *fd, int code ) {
   size_t i;
   for( i = 0; i < sizeof codes / sizeof codes[ 0 ]; i++ ) {
      if( codes[ i ].code == code ) {
         fprintf( fd, "%s\n", codes[ i ].name );
         return;
      }
   }
   fprintf( stderr, "yaml_native_probe: error code %d is not in the name "
            "table\n", code );
   exit( 2 );
}

/* Write the error just captured, with status "code", to "path". */
static void write_error( const char *path, int code ) {
   FILE *fd;
   int j;
   fd = fopen( path, "w" );
   if( !fd ) {
      perror( path );
      exit( 2 );
   }
   print_code( fd, code );
   for( j = 0; j < nmsg; j++ ) fprintf( fd, "%s\n", messages[ j ] );
   fclose( fd );
}

/* ------------------------------------------------------------------------
 * Lines: the sink a YamlChan writes to, and the source it reads from.
 * ---------------------------------------------------------------------- */

typedef struct {
   char **line;
   int n;
   int max;
} Lines;

static void add_line( Lines *lines, const char *line ) {
   if( lines->n == lines->max ) {
      lines->max = lines->max ? 2*lines->max : 256;
      lines->line = realloc( lines->line, lines->max*sizeof( *lines->line ) );
      if( !lines->line ) exit( 2 );
   }
   lines->line[ lines->n++ ] = strdup( line );
}

static void free_lines( Lines *lines ) {
   int i;
   for( i = 0; i < lines->n; i++ ) free( lines->line[ i ] );
   free( lines->line );
   lines->line = NULL;
   lines->n = 0;
   lines->max = 0;
}

static int same_lines( const Lines *a, const Lines *b ) {
   int i;
   if( a->n != b->n ) return 0;
   for( i = 0; i < a->n; i++ ) {
      if( strcmp( a->line[ i ], b->line[ i ] ) ) return 0;
   }
   return 1;
}

static Lines sunk;

static void sink( const char *line ) {
   add_line( &sunk, line );
}

/* Take the lines sunk so far, leaving the sink empty. */
static Lines take_lines( void ) {
   Lines result = sunk;
   sunk.line = NULL;
   sunk.n = 0;
   sunk.max = 0;
   return result;
}

static const Lines *source_lines;
static int source_next;

static const char *source( void ) {
   if( !source_lines || source_next >= source_lines->n ) return NULL;
   return source_lines->line[ source_next++ ];
}

/* Read the lines of the file "path", without their newlines. */
static Lines read_lines( const char *path ) {
   FILE *fd;
   Lines lines = { NULL, 0, 0 };
   char buf[ 65536 ];
   size_t len;
   fd = fopen( path, "r" );
   if( !fd ) {
      perror( path );
      exit( 2 );
   }
   while( fgets( buf, sizeof buf, fd ) ) {
      len = strlen( buf );
      if( len && buf[ len - 1 ] == '\n' ) {
         buf[ --len ] = 0;
      } else if( !feof( fd ) ) {
         fprintf( stderr, "%s: a line is too long\n", path );
         exit( 2 );
      }
      add_line( &lines, buf );
   }
   fclose( fd );
   return lines;
}

static void write_lines( const char *path, const Lines *lines ) {
   FILE *fd;
   int i;
   fd = fopen( path, "w" );
   if( !fd ) {
      perror( path );
      exit( 2 );
   }
   for( i = 0; i < lines->n; i++ ) fprintf( fd, "%s\n", lines->line[ i ] );
   fclose( fd );
}

/* Write "obj" to "path" with a default Channel; 1 if written. */
static int dump_to( AstObject *obj, const char *path ) {
   AstChannel *ch;
   int ok;
   ch = astChannel( NULL, NULL, " " );
   astSetC( ch, "SinkFile", path );
   ok = astWrite( ch, obj ) == 1 && astOK;
   astAnnul( ch );
   return ok;
}

/* ------------------------------------------------------------------------
 * The Objects the probe builds, by name.
 * ---------------------------------------------------------------------- */

static const char *built_names[] = {
   "scalar-types",
   "keymap-every-type",
   "table",
   "string-empty",
   "string-spaces",
   "string-quotes",
   "string-indicators",
   "string-tab",
   "string-non-ascii",
   "string-long",
   "string-looks-numeric",
   "string-looks-boolean",
   "string-looks-null",
   "string-frame-attributes",
   "int64-above-2-53",
   "double-bad",
   "double-infinite",
   "double-extremes",
   "double-negative-zero",
   "double-17-digits",
   "duplicate-name-ratemap",
   "cmpframe-tree",
   "id-ident",
   "channel",
   "fitschan-cards",
   "yamlchan",
};
#define NBUILT ( (int) ( sizeof built_names / sizeof built_names[ 0 ] ) )

static int is_built( const char *name ) {
   int i;
   for( i = 0; i < NBUILT; i++ ) {
      if( !strcmp( built_names[ i ], name ) ) return 1;
   }
   return 0;
}

/* A KeyMap holding each string of "values" under the key of the same index
   in "keys", "n" of them. */
static AstObject *string_keymap( int n, const char *keys[], const char *values[] ) {
   AstKeyMap *km;
   int i;
   km = astKeyMap( " " );
   for( i = 0; i < n; i++ ) astMapPut0C( km, keys[ i ], values[ i ], NULL );
   return (AstObject *) km;
}

#define STRING_KEYMAP( keys, values ) \
   string_keymap( (int) ( sizeof keys / sizeof keys[ 0 ] ), keys, values )

static AstObject *build( const char *name ) {

   if( !strcmp( name, "scalar-types" ) ) {
      AstKeyMap *km = astKeyMap( " " );
      astMapPut0I( km, "Int", 7, NULL );
      astMapPut0K( km, "Int64", (int64_t) -5, NULL );
      astMapPut0D( km, "Double", 2.5, NULL );
      astMapPut0C( km, "String", "text", "a comment" );
      return (AstObject *) km;
   }

   if( !strcmp( name, "keymap-every-type" ) ) {
      AstKeyMap *km = astKeyMap( " " );
      AstKeyMap *inner = astKeyMap( " " );
      AstZoomMap *zm = astZoomMap( 1, 2.0, " " );
      AstObject *objs[ 2 ];
      const char *cvec[] = { "a", "", "c d" };
      double dvec[] = { 1.0, AST__BAD, -3.25 };
      float fvec[] = { 0.5f, 1.5f };
      int ivec[] = { 1, -2, 3 };
      int64_t kvec[] = { INT64_C( 9007199254740993 ), -1 };
      short svec[] = { -32768, 32767 };
      unsigned char bvec[] = { 0, 255 };
      astMapPut0I( km, "Int", -7, NULL );
      astMapPut0S( km, "Short", (short) -300, NULL );
      astMapPut0B( km, "Byte", (unsigned char) 200, NULL );
      astMapPut0K( km, "Int64", INT64_C( 1234567890123 ), NULL );
      astMapPut0D( km, "Double", 0.125, NULL );
      astMapPut0D( km, "DoubleBad", AST__BAD, NULL );
      astMapPut0F( km, "Float", 0.1f, NULL );
      astMapPut0C( km, "String", "text", NULL );
      astMapPut0A( km, "Object", zm, NULL );
      astMapPutU( km, "Undefined", "an undefined entry" );
      astMapPut0I( inner, "Depth", 2, NULL );
      astMapPut0A( km, "KeyMap", inner, NULL );
      astMapPut1I( km, "IntVec", 3, ivec, NULL );
      astMapPut1S( km, "ShortVec", 2, svec, NULL );
      astMapPut1B( km, "ByteVec", 2, bvec, NULL );
      astMapPut1K( km, "Int64Vec", 2, kvec, NULL );
      astMapPut1D( km, "DoubleVec", 3, dvec, NULL );
      astMapPut1F( km, "FloatVec", 2, fvec, NULL );
      astMapPut1C( km, "StringVec", 3, cvec, NULL );
      objs[ 0 ] = (AstObject *) astZoomMap( 1, 3.0, " " );
      objs[ 1 ] = (AstObject *) astUnitMap( 2, " " );
      astMapPut1A( km, "ObjectVec", 2, objs, NULL );
      astAnnul( objs[ 0 ] );
      astAnnul( objs[ 1 ] );
      astAnnul( zm );
      astAnnul( inner );
      return (AstObject *) km;
   }

   if( !strcmp( name, "table" ) ) {
      AstTable *table = astTable( " " );
      int dims[] = { 2 };
      int ivals[] = { 4, 5 };
      astAddColumn( table, "Flux", AST__DOUBLETYPE, 0, NULL, "Jy" );
      astAddColumn( table, "Name", AST__STRINGTYPE, 0, NULL, "" );
      astAddColumn( table, "Pos", AST__INTTYPE, 1, dims, "pixel" );
      astMapPut0D( table, "Flux(1)", 1.5, NULL );
      astMapPut0C( table, "Name(1)", "first", NULL );
      astMapPut1I( table, "Pos(1)", 2, ivals, NULL );
      astMapPut0D( table, "Flux(2)", -0.75, NULL );
      astMapPut0C( table, "Name(2)", "2", NULL );
      astAddParameter( table, "Origin" );
      astMapPut0C( table, "Origin", "probe", NULL );
      return (AstObject *) table;
   }

   if( !strcmp( name, "string-empty" ) ) {
      AstKeyMap *km = astKeyMap( " " );
      const char *vec[] = { "", "x", "" };
      astMapPut0C( km, "Empty", "", NULL );
      astMapPut1C( km, "EmptyElements", 3, vec, NULL );
      return (AstObject *) km;
   }

   if( !strcmp( name, "string-spaces" ) ) {
      const char *keys[] = { "Leading", "Trailing", "Both", "Space", "Inner" };
      const char *values[] = { "  lead", "trail  ", " both ", " ", "a  b" };
      return STRING_KEYMAP( keys, values );
   }

   if( !strcmp( name, "string-quotes" ) ) {
      const char *keys[] = { "Single", "Double", "OnlySingle", "Both" };
      const char *values[] = { "it's", "say \"hi\"", "'", "'\"'" };
      return STRING_KEYMAP( keys, values );
   }

   if( !strcmp( name, "string-indicators" ) ) {
      const char *keys[] = { "Colon", "ColonSpace", "Hash", "SpaceHash",
                             "Dash", "Brace", "Bracket", "Ampersand",
                             "Star", "Bang", "Percent", "At", "Backslash",
                             "Pipe", "Greater", "Comma", "Question",
                             "Backtick" };
      const char *values[] = { "a:b", "a: b", "#a", "a #b", "- a", "{a}",
                               "[a]", "&a", "*a", "!a", "%a", "@a", "a\\b",
                               "|a", ">a", "a, b", "? a", "`a" };
      return STRING_KEYMAP( keys, values );
   }

   if( !strcmp( name, "string-tab" ) ) {
      const char *keys[] = { "Tab", "Trailing" };
      const char *values[] = { "a\tb", "end\t" };
      return STRING_KEYMAP( keys, values );
   }

   if( !strcmp( name, "string-non-ascii" ) ) {
      const char *keys[] = { "Unit", "Greek" };
      const char *values[] = { "\xc3\x85ngstr\xc3\xb6m", "\xce\xbcm" };
      return STRING_KEYMAP( keys, values );
   }

   if( !strcmp( name, "string-long" ) ) {
      const char *keys[] = { "Long" };
      const char *values[] = { "This string is longer than the eighty columns "
                               "the emitter writes in, and holds spaces at "
                               "which an emitter folding long lines could "
                               "break it." };
      return STRING_KEYMAP( keys, values );
   }

   if( !strcmp( name, "string-looks-numeric" ) ) {
      const char *keys[] = { "Int", "Float", "FloatPoint", "Exp", "Hex",
                             "Octal", "LeadingZero", "Inf", "NaN",
                             "Sexagesimal", "Bad" };
      const char *values[] = { "12", "1.0", "1.50", "1e5", "0x1F", "0o17",
                               "007", ".inf", ".nan", "1:30", "<bad>" };
      return STRING_KEYMAP( keys, values );
   }

   if( !strcmp( name, "string-looks-boolean" ) ) {
      const char *keys[] = { "True", "False", "Yes", "No", "On", "Off",
                             "Upper" };
      const char *values[] = { "true", "false", "yes", "no", "on", "off",
                               "TRUE" };
      return STRING_KEYMAP( keys, values );
   }

   if( !strcmp( name, "string-looks-null" ) ) {
      const char *keys[] = { "Null", "Tilde", "Upper" };
      const char *values[] = { "null", "~", "NULL" };
      return STRING_KEYMAP( keys, values );
   }

   if( !strcmp( name, "string-frame-attributes" ) ) {
      AstFrame *frame = astFrame( 2, " " );
      astSetC( frame, "Title", "Title: a # b, it's \"q\"" );
      astSetC( frame, "Label(1)", "1.0" );
      astSetC( frame, "Label(2)", "true" );
      astSetC( frame, "Domain", "D1" );
      return (AstObject *) frame;
   }

   if( !strcmp( name, "int64-above-2-53" ) ) {
      AstKeyMap *km = astKeyMap( " " );
      astMapPut0K( km, "TwoTo53Plus1", INT64_C( 9007199254740993 ), NULL );
      astMapPut0K( km, "Max", INT64_MAX, NULL );
      astMapPut0K( km, "Min", INT64_MIN, NULL );
      return (AstObject *) km;
   }

   if( !strcmp( name, "double-bad" ) ) {
      double shifts[] = { AST__BAD, 1.0 };
      return (AstObject *) astShiftMap( 2, shifts, " " );
   }

   if( !strcmp( name, "double-infinite" ) ) {
      double shifts[] = { INFINITY, -INFINITY };
      return (AstObject *) astShiftMap( 2, shifts, " " );
   }

   if( !strcmp( name, "double-extremes" ) ) {
      double shifts[] = { DBL_MAX, DBL_MIN, 4.9406564584124654e-324,
                          -2.2250738585072009e-308, 1.0e300, -1.0e-300 };
      return (AstObject *) astShiftMap( 6, shifts, " " );
   }

   if( !strcmp( name, "double-negative-zero" ) ) {
      AstKeyMap *km = astKeyMap( " " );
      double vec[] = { -0.0, 1.0 };
      astMapPut0D( km, "NegativeZero", -0.0, NULL );
      astMapPut1D( km, "Vector", 2, vec, NULL );
      return (AstObject *) km;
   }

   if( !strcmp( name, "double-17-digits" ) ) {
      double shifts[] = { 0.1 + 0.2, 1.0/3.0, 2.0, 123456789012345678.0 };
      return (AstObject *) astShiftMap( 4, shifts, " " );
   }

   if( !strcmp( name, "duplicate-name-ratemap" ) ) {
      AstMapping *zm = (AstMapping *) astZoomMap( 2, 4.0, " " );
      AstRateMap *rm;
      astInvert( zm );
      rm = astRateMap( zm, 1, 2, " " );
      astAnnul( zm );
      return (AstObject *) rm;
   }

   if( !strcmp( name, "cmpframe-tree" ) ) {
      AstFrame *sky = (AstFrame *) astSkyFrame( "System=Galactic" );
      AstFrame *spec = (AstFrame *) astSpecFrame( "System=VRAD,RestFreq=1.4 GHz" );
      AstFrame *time = (AstFrame *) astTimeFrame( "TimeScale=TAI" );
      AstFrame *inner = (AstFrame *) astCmpFrame( sky, spec, " " );
      AstCmpFrame *outer = astCmpFrame( inner, time, "Title=A tree" );
      astAnnul( sky );
      astAnnul( spec );
      astAnnul( time );
      astAnnul( inner );
      return (AstObject *) outer;
   }

   if( !strcmp( name, "id-ident" ) ) {
      AstZoomMap *zm = astZoomMap( 1, 2.0, " " );
      astSetC( zm, "ID", "the ID" );
      astSetC( zm, "Ident", "the Ident" );
      return (AstObject *) zm;
   }

   if( !strcmp( name, "channel" ) ) {
      return (AstObject *) astChannel( NULL, NULL,
                                       "Indent=2,Comment=0,Full=1,Skip=1,"
                                       "ReportLevel=2,Strict=1" );
   }

   if( !strcmp( name, "fitschan-cards" ) ) {
      AstFitsChan *fc = astFitsChan( NULL, NULL, "Encoding=FITS-WCS" );
      astPutFits( fc, "NAXIS   =                    2 / number of axes", 0 );
      astPutFits( fc, "CRVAL1  =                 10.5", 0 );
      astPutFits( fc, "CTYPE1  = 'RA---TAN'           / a 'quoted' type", 0 );
      astPutFits( fc, "SIMPLE  =                    T", 0 );
      astPutFits( fc, "COMMENT a comment card: with a colon", 0 );
      astPutFits( fc, "BLANK   = ''", 0 );
      astPutFits( fc, "BIGINT  =         123456789012", 0 );
      astClear( fc, "Card" );
      return (AstObject *) fc;
   }

   if( !strcmp( name, "yamlchan" ) ) {
      return (AstObject *) astYamlChan( NULL, NULL,
                                        "YamlEncoding=NATIVE,Indent=3,"
                                        "Comment=0" );
   }

   fprintf( stderr, "yaml_native_probe: no Object %s\n", name );
   return NULL;
}

/* ------------------------------------------------------------------------
 * The modes.
 * ---------------------------------------------------------------------- */

static int dump_one( const char *dir, const char *name ) {
   AstObject *obj;
   char path[ 4096 ];
   int ok = 0;
   astBegin;
   obj = build( name );
   if( !obj || !astOK ) {
      fprintf( stderr, "yaml_native_probe: cannot build %s\n", name );
      astClearStatus;
   } else {
      snprintf( path, sizeof path, "%s/%s.native", dir, name );
      ok = dump_to( obj, path );
      if( !ok ) {
         fprintf( stderr, "yaml_native_probe: cannot dump %s\n", name );
         astClearStatus;
      }
   }
   astEnd;
   return ok;
}

/* A row of cases.txt. */
typedef struct {
   char name[ 256 ];
   char kind[ 32 ];
   int full;
} Row;

/* Find the row for case "name" in the file "path"; 1 if found. */
static int find_row( const char *path, const char *name, Row *row ) {
   FILE *fd;
   char line[ 8192 ];
   char *tok;
   char *save;
   int found = 0;

   fd = fopen( path, "r" );
   if( !fd ) {
      perror( path );
      exit( 2 );
   }
   while( !found && fgets( line, sizeof line, fd ) ) {
      tok = strtok_r( line, " \t\r\n", &save );
      if( !tok || tok[ 0 ] == '#' || strcmp( tok, name ) ) continue;
      found = 1;
      memset( row, 0, sizeof *row );
      snprintf( row->name, sizeof row->name, "%s", tok );
      tok = strtok_r( NULL, " \t\r\n", &save );
      snprintf( row->kind, sizeof row->kind, "%s", tok ? tok : "" );
      tok = strtok_r( NULL, " \t\r\n", &save );
      if( !tok || ( strcmp( tok, "-1" ) && strcmp( tok, "0" ) && strcmp( tok, "1" ) ) ) {
         fprintf( stderr, "%s: case %s: the third field is not -1, 0 or 1\n",
                  path, name );
         exit( 2 );
      }
      row->full = atoi( tok );
   }
   fclose( fd );
   return found;
}

/* Write "obj" through a NATIVE YamlChan with Full "full". The lines are
   returned in "lines" and the status in "code"; the status is cleared.
   The value astWrite returns is returned. */
static int write_native( AstObject *obj, int full, Lines *lines, int *code ) {
   AstYamlChan *ch;
   int nobj;
   reset_err();
   ch = astYamlChan( NULL, sink, "YamlEncoding=NATIVE" );
   astSetI( ch, "Full", full );
   astSetPutErr( capture_err );
   nobj = astWrite( ch, obj );
   astSetPutErr( NULL );
   *code = astStatus;
   astClearStatus;
   astAnnul( ch );
   *lines = take_lines();
   return nobj;
}

/* The texts astWarnings returned after the last read_once, in order. */
static Lines warnings;

/* Read the next Object with the YamlChan "ch", whose source is "lines".
   The status is returned in "code" and cleared, and the warnings of the
   read in "warnings". */
static AstObject *read_once( AstYamlChan *ch, int *code ) {
   AstKeyMap *warn;
   AstObject *obj;
   char key[ 32 ];
   const char *text;
   int i;
   reset_err();
   astSetPutErr( capture_err );
   obj = astRead( ch );
   astSetPutErr( NULL );
   *code = astStatus;
   astClearStatus;
   free_lines( &warnings );
   warn = astWarnings( ch );
   if( warn ) {
      for( i = 1; ; i++ ) {
         snprintf( key, sizeof key, "Warning_%d", i );
         if( !astMapGet0C( warn, key, &text ) ) break;
         add_line( &warnings, text );
      }
      if( i - 1 != astMapSize( warn ) ) {
         fprintf( stderr, "yaml_native_probe: astWarnings has %d entries "
                  "but no Warning_%d\n", astMapSize( warn ), i );
         exit( 2 );
      }
      warn = astAnnul( warn );
   }
   astClearStatus;
   return obj;
}

/* A YamlChan reading "lines", with its YamlEncoding set to "encoding",
   or left unset if "encoding" is NULL. */
static AstYamlChan *open_reader( const Lines *lines, const char *encoding ) {
   AstYamlChan *ch;
   ch = astYamlChan( source, NULL, " " );
   if( encoding ) astSetC( ch, "YamlEncoding", encoding );
   source_lines = lines;
   source_next = 0;
   return ch;
}

/* Close a YamlChan of open_reader, giving its YamlEncoding in "after"
   ("unset" when it is not set). */
static void close_reader( AstYamlChan *ch, char *after, size_t afterlen ) {
   source_lines = NULL;
   if( astTest( ch, "YamlEncoding" ) ) {
      snprintf( after, afterlen, "%s", astGetC( ch, "YamlEncoding" ) );
   } else {
      snprintf( after, afterlen, "unset" );
   }
   astClearStatus;
   astAnnul( ch );
}

/* Read an Object from "lines" with a YamlChan whose YamlEncoding is set
   to "encoding", or left unset if "encoding" is NULL. The status is
   returned in "code" and cleared, the YamlEncoding after the read in
   "after" ("unset" when it is not set), and the warnings of the read in
   "warnings". */
static AstObject *read_native( const Lines *lines, const char *encoding,
                               int *code, char *after, size_t afterlen ) {
   AstYamlChan *ch;
   AstObject *obj;
   ch = open_reader( lines, encoding );
   obj = read_once( ch, code );
   close_reader( ch, after, afterlen );
   return obj;
}

static void print_messages( FILE *fd ) {
   int j;
   for( j = 0; j < nmsg; j++ ) fprintf( fd, "   %s\n", messages[ j ] );
}

static int run_write( const char *inputs, const Row *row, const char *outdir ) {
   AstChannel *ch;
   AstObject *obj;
   AstObject *built;
   AstObject *back;
   Lines first, second, from_built;
   char after[ 64 ];
   char path[ 4096 ];
   char *before, *after1, *after2, *expect, *got;
   int code, nobj;
   int defect = 0;
   int read_error;

   read_error = !strcmp( row->kind, "write-read-error" );
   snprintf( path, sizeof path, "%s/%s.native", inputs, row->name );
   if( read_error ) {
      obj = build( row->name );
   } else {
      ch = astChannel( NULL, NULL, " " );
      astSetC( ch, "SourceFile", path );
      obj = astRead( ch );
      astAnnul( ch );
   }
   if( !obj || !astOK ) {
      fprintf( stderr, "case %s: no Object from %s\n", row->name,
               read_error ? "the probe" : path );
      return 2;
   }

/* Write it twice, comparing its dump before and after each write. */
   before = astToString( obj );
   nobj = write_native( obj, row->full, &first, &code );
   if( code || nobj != 1 ) {
      fprintf( stderr, "case %s: astWrite returned %d with status %d\n",
               row->name, nobj, code );
      print_messages( stderr );
      return 3;
   }
   after1 = astToString( obj );
   nobj = write_native( obj, row->full, &second, &code );
   after2 = astToString( obj );
   if( code || nobj != 1 || !same_lines( &first, &second ) ) {
      fprintf( stderr, "case %s: the second write differs from the first\n",
               row->name );
      defect = 1;
   }
   if( strcmp( before, after1 ) || strcmp( after1, after2 ) ) {
      fprintf( stderr, "case %s: a write changes the Object's Native dump\n",
               row->name );
      defect = 1;
   }

/* An Object the probe builds must write as the one read from its dump. */
   if( !read_error && is_built( row->name ) ) {
      built = build( row->name );
      if( !built || !astOK ) {
         fprintf( stderr, "case %s: cannot build the Object\n", row->name );
         return 2;
      }
      nobj = write_native( built, row->full, &from_built, &code );
      if( code || nobj != 1 || !same_lines( &first, &from_built ) ) {
         fprintf( stderr, "case %s: the Object built and the one read from "
                  "%s write differently\n", row->name, path );
         return 2;
      }
      free_lines( &from_built );
      astAnnul( built );
   }

   snprintf( path, sizeof path, "%s/%s.yaml", outdir, row->name );
   write_lines( path, &first );

/* Read it back with YamlEncoding unset. */
   back = read_native( &first, NULL, &code, after, sizeof after );
   if( read_error ) {
      if( !code ) {
         fprintf( stderr, "case %s: C reads back what it wrote, so the case "
                  "is a write case\n", row->name );
         return 2;
      }
      if( back ) {
         fprintf( stderr, "case %s: astRead gave an Object and an error\n",
                  row->name );
         return 2;
      }
      snprintf( path, sizeof path, "%s/%s.readback.error", outdir, row->name );
      write_error( path, code );
      printf( "OUTCOME %s yaml\n", row->name );
      astFree( before );
      astFree( after1 );
      astFree( after2 );
      free_lines( &first );
      free_lines( &second );
      astAnnul( obj );
      return defect ? 3 : 0;
   }
   if( code || !back ) {
      fprintf( stderr, "case %s: C cannot read back what it wrote "
               "(status %d)\n", row->name, code );
      print_messages( stderr );
      return 3;
   }
   if( strcmp( after, "NATIVE" ) ) {
      fprintf( stderr, "case %s: the read back leaves YamlEncoding %s\n",
               row->name, after );
      defect = 1;
   }
   snprintf( path, sizeof path, "%s/%s.readback.native", outdir, row->name );
   if( !dump_to( back, path ) ) {
      fprintf( stderr, "case %s: cannot write %s\n", row->name, path );
      return 2;
   }
   expect = astToString( obj );
   got = astToString( back );
   if( strcmp( expect, got ) ) {
      fprintf( stderr, "case %s: C reads back an Object whose dump differs "
               "from the Object written\n", row->name );
      defect = 1;
   }

   printf( "OUTCOME %s yaml\n", row->name );
   astFree( expect );
   astFree( got );
   astFree( before );
   astFree( after1 );
   astFree( after2 );
   free_lines( &first );
   free_lines( &second );
   astAnnul( back );
   astAnnul( obj );
   return defect ? 3 : 0;
}

/* Write the outcome of a read of the document case "name", whose files
   are named "<stem>.<ext>" in "outdir": the Object "obj", the error
   "code", or neither, and the warnings of the read. The outcome is
   returned as "object", "error" or "none", or NULL when a file cannot be
   written or the read gave both an Object and an error. */
static const char *write_outcome( const char *name, const char *outdir,
                                  const char *stem, AstObject *obj,
                                  int code ) {
   FILE *fd;
   char path[ 4096 ];
   const char *got;

   if( code ) {
      got = "error";
      snprintf( path, sizeof path, "%s/%s.error", outdir, stem );
      write_error( path, code );
      if( obj ) {
         fprintf( stderr, "case %s: astRead gave an Object and an error\n",
                  name );
         return NULL;
      }
   } else if( obj ) {
      got = "object";
      snprintf( path, sizeof path, "%s/%s.readback.native", outdir, stem );
      if( !dump_to( obj, path ) ) {
         fprintf( stderr, "case %s: cannot write %s\n", name, path );
         return NULL;
      }
      astAnnul( obj );
   } else {
      got = "none";
      snprintf( path, sizeof path, "%s/%s.none", outdir, stem );
      fd = fopen( path, "w" );
      if( !fd ) {
         perror( path );
         return NULL;
      }
      fclose( fd );
   }
   if( warnings.n > 0 ) {
      snprintf( path, sizeof path, "%s/%s.warnings", outdir, stem );
      write_lines( path, &warnings );
   }
   return got;
}

static int run_doc( const char *cases, const Row *row, const char *outdir ) {
   AstObject *obj;
   AstYamlChan *ch;
   FILE *fd;
   Lines doc;
   char after[ 64 ];
   char path[ 4096 ];
   char stem[ 256 ];
   char *slash;
   const char *encoding;
   const char *got;
   int code;
   int nread;
   int iread;

   nread = 1;
   if( !strcmp( row->kind, "doc" ) ) {
      encoding = NULL;
   } else if( !strcmp( row->kind, "doc-native" ) ) {
      encoding = "NATIVE";
   } else if( !strcmp( row->kind, "doc-asdf" ) ) {
      encoding = "ASDF";
   } else if( !strcmp( row->kind, "doc-reads" ) ) {
      encoding = NULL;
      nread = DOC_READS;
   } else {
      fprintf( stderr, "case %s: unknown kind %s\n", row->name, row->kind );
      return 2;
   }
   if( row->full != 0 ) {
      fprintf( stderr, "case %s: a document case has Full 0\n", row->name );
      return 2;
   }

   snprintf( path, sizeof path, "%s", cases );
   slash = strrchr( path, '/' );
   if( slash ) {
      slash[ 1 ] = 0;
   } else {
      path[ 0 ] = 0;
   }
   snprintf( path + strlen( path ), sizeof path - strlen( path ), "docs/%s.yaml",
             row->name );
   doc = read_lines( path );

   ch = open_reader( &doc, encoding );
   for( iread = 1; iread <= nread; iread++ ) {
      obj = read_once( ch, &code );
      if( nread == 1 ) {
         snprintf( stem, sizeof stem, "%s", row->name );
      } else {
         snprintf( stem, sizeof stem, "%s.read%d", row->name, iread );
      }
      got = write_outcome( row->name, outdir, stem, obj, code );
      if( !got ) return 2;
      printf( "OUTCOME %s %s\n", stem, got );
   }
   close_reader( ch, after, sizeof after );

   snprintf( path, sizeof path, "%s/%s.encoding", outdir, row->name );
   fd = fopen( path, "w" );
   if( !fd ) {
      perror( path );
      return 2;
   }
   fprintf( fd, "%s\n", after );
   fclose( fd );

   free_lines( &doc );
   return 0;
}

static int run_case( const char *cases, const char *name, const char *inputs,
                     const char *outdir ) {
   Row row;
   if( !find_row( cases, name, &row ) ) {
      fprintf( stderr, "%s: no case %s\n", cases, name );
      return 2;
   }
   if( !strcmp( row.kind, "write" ) || !strcmp( row.kind, "write-read-error" ) ) {
      return run_write( inputs, &row, outdir );
   }
   return run_doc( cases, &row, outdir );
}

int main( int argc, char **argv ) {
   int i;
   int ok;
   int result;

   if( argc == 2 && !strcmp( argv[ 1 ], "--list" ) ) {
      for( i = 0; i < NBUILT; i++ ) printf( "%s\n", built_names[ i ] );
      return 0;
   }
   if( argc >= 3 && !strcmp( argv[ 1 ], "--dump" ) ) {
      ok = 1;
      for( i = 3; i < argc; i++ ) {
         if( !dump_one( argv[ 2 ], argv[ i ] ) ) ok = 0;
      }
      return ok ? 0 : 1;
   }
   if( argc == 6 && !strcmp( argv[ 1 ], "--case" ) ) {
      astBegin;
      result = run_case( argv[ 2 ], argv[ 3 ], argv[ 4 ], argv[ 5 ] );
      astEnd;
      return result;
   }
   fprintf( stderr, "usage: %s --list\n"
                    "       %s --dump <directory> <name>...\n"
                    "       %s --case <cases.txt> <case> <inputs> <directory>\n",
            argv[ 0 ], argv[ 0 ], argv[ 0 ] );
   return 2;
}
