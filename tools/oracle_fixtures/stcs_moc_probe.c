/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* stcs_moc_probe -- capture the Mocs astAddRegion (moc.c) makes of the
 * documents of the STC-S corpus.
 *
 * Run from crates/starlink-ast/tests/fixtures.  The first word of each
 * non-comment line of stcs/corpus.txt names a document, whose text is
 * stcs/<name>.stcs.  Each is read through an StcsChan with
 * "ReportLevel=3,StcsArea=1,StcsCoords=0,StcsProps=0"; a document whose
 * read fails, gives no object or gives an object that is not a Region is
 * passed over in silence.
 *
 * Each Region is added with AST__OR to a new Moc at MaxOrder 8, 10 and 12
 * with MinOrder left at its default (the "default" setting), and, at each of
 * those orders no greater than the bound of --exhaustive-max N (default 10,
 * at least 8), to a Moc with MinOrder equal to MaxOrder (the "exhaustive"
 * setting).  The two are compared as testmoc.c's checkSameCells compares
 * them: a copy of the default Moc has the exhaustive one added with
 * AST__XOR, and its MocLength is 0 when they hold the same cells.  If
 * astAddRegion sets the error status, the status and the first error
 * message (after the context message naming the calling routine) are
 * recorded, the status is cleared and the document's remaining Mocs are
 * not built.  Each document's Mocs are built in a forked child, which
 * passes its rows back through a pipe, so that a crash in the library ends
 * only that document: it is recorded as a NO_MOC row with minus the signal
 * number as the status and the message "signal <N> (<description>) in
 * astAddRegion at MaxOrder <order>", <order> being the first order the
 * child had not finished, and the probe still exits with status 0.  The
 * child writes no core file.
 *
 * Standard output is Rust source for
 * crates/starlink-ast/tests/stcs_moc_oracle/cases.rs: HEAD, from AST_HEAD in
 * the environment or "unknown"; CASES, one row per default Moc,
 * (document, MaxOrder, MinOrder after the add, MocLength, string MOC);
 * XORS, one row per exhaustive Moc, (document, MaxOrder, XOR MocLength);
 * and NO_MOC, (document, status, first error message or the signal).
 * Rows are in corpus order, and by order within a document.
 *
 * Standard error has one tab-separated row per Moc built,
 *
 *   document  order  setting  seconds  moclength  xor
 *
 * where setting is "default" or "exhaustive", seconds the wall time of
 * astAddRegion by clock_gettime(CLOCK_MONOTONIC) with six decimals, and
 * xor the XOR MocLength on an exhaustive row and "-" on a default row.
 * The child writes these rows and flushes standard error after each; both
 * streams are flushed after each document.
 *
 * Any other argument, or N below 8, prints a usage line on standard error
 * and exits with status 2.
 *
 * Captured from the head of Starlink/ast pull request 124 with
 *
 *   AST_REFERENCE=/lscratch/timj/ast-pr124 tools/oracle_fixtures/check_probes_fresh.sh --write stcs_moc_probe
 *
 * which runs it from the fixtures directory with AST_HEAD set as probes.tsv
 * records.
 */
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <sys/resource.h>
#include <sys/types.h>
#include <sys/wait.h>
#include <unistd.h>
#include "ast.h"

#define NORDERS 3
static const int ORDERS[ NORDERS ] = { 8, 10, 12 };

/* A growing, null-terminated text. */
typedef struct {
   char *text;
   size_t len;
   size_t cap;
} Text;

static void *checked( void *p ) {
   if( !p ) {
      fprintf( stderr, "out of memory\n" );
      exit( 2 );
   }
   return p;
}

static void text_init( Text *t ) {
   t->cap = 256;
   t->len = 0;
   t->text = checked( malloc( t->cap ) );
   t->text[ 0 ] = '\0';
}

static void text_free( Text *t ) {
   free( t->text );
   t->text = NULL;
   t->len = t->cap = 0;
}

static void text_append( Text *t, const char *s ) {
   size_t n = strlen( s );
   if( t->len + n + 1 > t->cap ) {
      while( t->len + n + 1 > t->cap ) t->cap *= 2;
      t->text = checked( realloc( t->text, t->cap ) );
   }
   memcpy( t->text + t->len, s, n + 1 );
   t->len += n;
}

/* Append "s" to "t" as a Rust string literal. */
static void text_str( Text *t, const char *s ) {
   char c[ 3 ] = { 0, 0, 0 };
   text_append( t, "\"" );
   for( ; *s; s++ ) {
      if( *s == '\n' ) {
         text_append( t, "\\n" );
      } else {
         c[ 0 ] = *s;
         c[ 1 ] = 0;
         if( *s == '"' || *s == '\\' ) {
            c[ 0 ] = '\\';
            c[ 1 ] = *s;
         }
         text_append( t, c );
      }
   }
   text_append( t, "\"" );
}

/* The remainder of the text the source delivers lines from. */
static char *source_pos = NULL;
static char *source_end = NULL;

/* Deliver the next line of the source text, without its newline (or the
   carriage return before one), as check_stcs_corpus.c does. */
static const char *source( void ) {
   char *line;
   char *nl;
   size_t n;

   if( !source_pos || source_pos >= source_end ) return NULL;
   line = source_pos;
   nl = memchr( line, '\n', (size_t) ( source_end - line ) );
   if( nl ) {
      *nl = '\0';
      source_pos = nl + 1;
   } else {
      source_pos = source_end;
   }
   n = strlen( line );
   if( n && line[ n - 1 ] == '\r' ) line[ n - 1 ] = '\0';
   return line;
}

/* The first error message astPutErr received while capturing, passing
   over the context message naming the calling routine, and the number of
   messages received. */
static char first_error[ 4096 ];
static int have_error = 0;
static int nmessages = 0;

static void capture_err( int status_value, const char *message ) {
   (void) status_value;
   nmessages++;
   if( nmessages == 1 && !strncmp( message, "AST: Error", 10 ) ) return;
   if( !have_error ) {
      snprintf( first_error, sizeof first_error, "%s", message );
      have_error = 1;
   }
}

/* Read the whole of a file, or exit with status 2. */
static char *read_file( const char *path ) {
   char buf[ 4096 ];
   size_t n;
   Text t;
   FILE *fp = fopen( path, "rb" );
   if( !fp ) {
      fprintf( stderr, "cannot open %s\n", path );
      exit( 2 );
   }
   text_init( &t );
   while( ( n = fread( buf, 1, sizeof buf - 1, fp ) ) > 0 ) {
      buf[ n ] = '\0';
      text_append( &t, buf );
   }
   fclose( fp );
   return t.text;
}

/* Read a document through an StcsChan, returning the Region it gives or
   NULL, with the status cleared.  Error messages go to capture_err, so a
   document that does not read is passed over in silence. */
static AstRegion *read_region( char *doc ) {
   AstStcsChan *ch;
   AstObject *obj;

   source_pos = doc;
   source_end = doc + strlen( doc );
   ch = astStcsChan( source, NULL,
                     "ReportLevel=3,StcsArea=1,StcsCoords=0,StcsProps=0" );
   astSetPutErr( capture_err );
   obj = astRead( ch );
   astSetPutErr( NULL );
   ch = astAnnul( ch );
   source_pos = source_end = NULL;
   if( !astOK ) {
      astClearStatus;
      return NULL;
   }
   if( obj && !astIsARegion( obj ) ) obj = astAnnul( obj );
   return (AstRegion *) obj;
}

static double now( void ) {
   struct timespec ts;
   clock_gettime( CLOCK_MONOTONIC, &ts );
   return ts.tv_sec + 1.0e-9*ts.tv_nsec;
}

/* Add "region" to a new Moc at "maxorder", and at MinOrder "minorder"
   when it is not negative, returning the Moc and the wall time, or NULL
   with the status left set. */
static AstMoc *add( AstRegion *region, int maxorder, int minorder,
                    double *seconds ) {
   AstMoc *moc = astMoc( " " );
   double t0;
   astSetI( moc, "MaxOrder", maxorder );
   if( minorder >= 0 ) astSetI( moc, "MinOrder", minorder );
   t0 = now();
   astAddRegion( moc, AST__OR, region );
   *seconds = now() - t0;
   if( !astOK ) {
      moc = astAnnul( moc );
      return NULL;
   }
   return moc;
}

/* The string serialization of "moc", which the caller frees. */
static char *moc_string( AstMoc *moc ) {
   size_t size = 0;
   char *s;
   astGetMocString( moc, 0, 0, NULL, &size );
   s = checked( malloc( size + 1 ) );
   if( size > 0 ) astGetMocString( moc, 0, size, s, &size );
   s[ size ] = '\0';
   return s;
}

/* Build the Mocs of "region", the document "name", writing one tagged
   line per row to "out": "C" and a CASES row, "X" and an XORS row, "N" and
   a NO_MOC row, and "D" and the index in ORDERS of each order finished.
   Run in a child process, so that a crash in the library ends only it. */
static void build_mocs( AstRegion *region, const char *name,
                        int exhaustive_max, FILE *out ) {
   AstMoc *moc, *exh, *diff;
   Text lit;
   char *mocstr;
   double seconds;
   int i, length, xor;

   first_error[ 0 ] = '\0';
   have_error = 0;
   nmessages = 0;
   astSetPutErr( capture_err );
   for( i = 0; i < NORDERS; i++ ) {
      moc = add( region, ORDERS[ i ], -1, &seconds );
      if( !moc ) break;
      length = astGetI( moc, "MocLength" );
      mocstr = moc_string( moc );
      text_init( &lit );
      text_str( &lit, mocstr );
      fprintf( out, "C    (\"%s\", %d, %d, %d, %s),\n", name, ORDERS[ i ],
               astGetI( moc, "MinOrder" ), length, lit.text );
      text_free( &lit );
      free( mocstr );
      fprintf( stderr, "%s\t%d\tdefault\t%.6f\t%d\t-\n", name, ORDERS[ i ],
               seconds, length );
      fflush( stderr );

      if( ORDERS[ i ] <= exhaustive_max ) {
         exh = add( region, ORDERS[ i ], ORDERS[ i ], &seconds );
         if( !exh ) {
            moc = astAnnul( moc );
            break;
         }
         diff = astCopy( moc );
         astAddRegion( diff, AST__XOR, exh );
         xor = astGetI( diff, "MocLength" );
         if( !astOK ) {
            diff = astAnnul( diff );
            exh = astAnnul( exh );
            moc = astAnnul( moc );
            break;
         }
         fprintf( out, "X    (\"%s\", %d, %d),\n", name, ORDERS[ i ], xor );
         fprintf( stderr, "%s\t%d\texhaustive\t%.6f\t%d\t%d\n", name,
                  ORDERS[ i ], seconds, astGetI( exh, "MocLength" ), xor );
         fflush( stderr );
         diff = astAnnul( diff );
         exh = astAnnul( exh );
      }
      moc = astAnnul( moc );
      fprintf( out, "D%d\n", i );
      fflush( out );
   }
   astSetPutErr( NULL );
   if( !astOK ) {
      text_init( &lit );
      text_str( &lit, first_error );
      fprintf( out, "N    (\"%s\", %d, %s),\n", name, astStatus, lit.text );
      text_free( &lit );
      astClearStatus;
   }
   fflush( out );
}

/* Read all of the file descriptor "fd" into a Text, which the caller
   frees. */
static Text read_all( int fd ) {
   char buf[ 65536 ];
   ssize_t n;
   Text t;
   text_init( &t );
   for( ;; ) {
      n = read( fd, buf, sizeof buf - 1 );
      if( n < 0 && errno == EINTR ) continue;
      if( n <= 0 ) break;
      buf[ n ] = '\0';
      text_append( &t, buf );
   }
   return t;
}

static void usage( void ) {
   fprintf( stderr, "usage: stcs_moc_probe [--exhaustive-max N]   (N at least 8; "
            "run from crates/starlink-ast/tests/fixtures)\n" );
   exit( 2 );
}

int main( int argc, char **argv ) {
   const char *head = getenv( "AST_HEAD" );
   char *corpus, *line, *next, *doc, *end, *row, *nrow;
   char name[ 256 ], path[ 512 ], buf[ 512 ];
   int exhaustive_max = 10;
   int status = 0;
   int fds[ 2 ];
   int done, wstatus, sig;
   pid_t pid;
   AstRegion *region;
   Text xors, nomoc, rows;
   FILE *out;

   if( argc == 3 && !strcmp( argv[ 1 ], "--exhaustive-max" ) ) {
      long n = strtol( argv[ 2 ], &end, 10 );
      if( end == argv[ 2 ] || *end || n < 8 ) usage();
      exhaustive_max = n > 1000 ? 1000 : (int) n;
   } else if( argc != 1 ) {
      usage();
   }
   if( !head ) head = "unknown";

   astWatch( &status );
   corpus = read_file( "stcs/corpus.txt" );
   text_init( &xors );
   text_init( &nomoc );

   printf( "// Generated by tools/oracle_fixtures/stcs_moc_probe.c. Do not edit.\n" );
   printf( "// Captured from Starlink/ast %s.\n\n", head );
   printf( "/// The commit of Starlink/ast the library was built from, `AST_HEAD` in the environment, or \"unknown\".\n" );
   printf( "pub const HEAD: &str = \"%s\";\n\n", head );
   printf( "/// `(document, MaxOrder, MinOrder as reported after the add, MocLength, string MOC)` for every\n" );
   printf( "/// corpus document that reads to a Region astAddRegion makes a Moc of, at MaxOrder 8, 10 and 12\n" );
   printf( "/// with MinOrder left at its default.\n" );
   printf( "pub type Case = (&'static str, i32, i32, i32, &'static str);\n" );
   printf( "pub const CASES: &[Case] = &[\n" );

   for( line = corpus; line && *line; line = next ) {
      next = strchr( line, '\n' );
      if( next ) *next++ = '\0';
      if( sscanf( line, "%255s", name ) != 1 || name[ 0 ] == '#' ) continue;

      if( (size_t) snprintf( path, sizeof path, "stcs/%s.stcs", name ) >= sizeof path ) {
         fprintf( stderr, "path too long: stcs/%s.stcs\n", name );
         exit( 2 );
      }
      doc = read_file( path );
      region = read_region( doc );
      free( doc );
      if( !region ) continue;

/* The child inherits the buffers, so empty them first. */
      fflush( stdout );
      fflush( stderr );
      if( pipe( fds ) ) {
         perror( "pipe" );
         exit( 2 );
      }
      pid = fork();
      if( pid < 0 ) {
         perror( "fork" );
         exit( 2 );
      }
      if( pid == 0 ) {
         struct rlimit nocore = { 0, 0 };
         setrlimit( RLIMIT_CORE, &nocore );
         close( fds[ 0 ] );
         out = fdopen( fds[ 1 ], "w" );
         if( !out ) _exit( 2 );
         build_mocs( region, name, exhaustive_max, out );
         fclose( out );
         fflush( stderr );
         _exit( 0 );
      }
      close( fds[ 1 ] );
      rows = read_all( fds[ 0 ] );
      close( fds[ 0 ] );
      while( waitpid( pid, &wstatus, 0 ) < 0 ) {
         if( errno != EINTR ) {
            perror( "waitpid" );
            exit( 2 );
         }
      }

/* Sort the child's rows into the three constants.  A row without its
   newline was cut short by a crash and is dropped. */
      done = -1;
      for( row = rows.text; *row; row = nrow ) {
         nrow = strchr( row, '\n' );
         if( !nrow ) break;
         *nrow++ = '\0';
         if( row[ 0 ] == 'C' ) {
            printf( "%s\n", row + 1 );
         } else if( row[ 0 ] == 'X' ) {
            text_append( &xors, row + 1 );
            text_append( &xors, "\n" );
         } else if( row[ 0 ] == 'N' ) {
            text_append( &nomoc, row + 1 );
            text_append( &nomoc, "\n" );
         } else if( row[ 0 ] == 'D' ) {
            done = atoi( row + 1 );
         }
      }
      text_free( &rows );

      if( WIFSIGNALED( wstatus ) ) {
         sig = WTERMSIG( wstatus );
         snprintf( buf, sizeof buf, "signal %d (%s) in astAddRegion at MaxOrder %d",
                   sig, strsignal( sig ),
                   done + 1 < NORDERS ? ORDERS[ done + 1 ] : ORDERS[ NORDERS - 1 ] );
         text_init( &rows );
         text_str( &rows, buf );
         snprintf( buf, sizeof buf, "    (\"%s\", %d, ", name, -sig );
         text_append( &nomoc, buf );
         text_append( &nomoc, rows.text );
         text_append( &nomoc, "),\n" );
         text_free( &rows );
      } else if( !WIFEXITED( wstatus ) || WEXITSTATUS( wstatus ) != 0 ) {
         fprintf( stderr, "%s: the child exited with status %d\n", name,
                  WIFEXITED( wstatus ) ? WEXITSTATUS( wstatus ) : -1 );
         exit( 2 );
      }
      region = astAnnul( region );
      fflush( stdout );
      fflush( stderr );
   }

   printf( "];\n\n" );
   printf( "/// `(document, MaxOrder, MocLength of the default Moc XOR the Moc with MinOrder equal to MaxOrder)`,\n" );
   printf( "/// at MaxOrder 8 and 10.\n" );
   printf( "pub type Xor = (&'static str, i32, i32);\n" );
   printf( "pub const XORS: &[Xor] = &[\n%s];\n\n", xors.text );
   printf( "/// `(document, status, the first error message)` for a document that reads to a Region astAddRegion\n" );
   printf( "/// makes no Moc of; the status is astStatus's code, or minus the signal number when the library\n" );
   printf( "/// crashed.\n" );
   printf( "pub const NO_MOC: &[(&'static str, i32, &'static str)] = &[\n%s];\n",
           nomoc.text );
   fflush( stdout );

   text_free( &xors );
   text_free( &nomoc );
   free( corpus );
   return 0;
}
