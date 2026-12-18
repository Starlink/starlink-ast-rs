/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* yaml_write_probe -- write Objects as ASDF through a YamlChan with the C
 * library, for the oracles of crates/starlink-ast/tests/.
 *
 *   ./yaml_write_probe <case> <document.asdf>
 *   ./yaml_write_probe --list
 *   ./yaml_write_probe --dump <directory> <name>...
 *   ./yaml_write_probe --case <cases.txt> <case> <directory>
 *
 * The first form writes, with a default YamlChan through SinkFile, one of
 * the FrameSets that ast_tester/testyamlchan.c builds by hand and writes:
 *
 *   fitswcs-handbuilt   the chain of test_fitswcs_imaging_handbuilt
 *   divide-handbuilt    the divide of test_divide_roundtrip
 *
 * and exits 0 when the document is written, 1 otherwise.
 * recapture_yamlchan_read_oracle.sh runs it for each document of
 * crates/starlink-ast/tests/yamlchan_read_oracle/c_written/.
 *
 * --list prints the name of each Object the probe builds, one to a line.
 *
 * --dump writes each named Object the probe builds as <name>.native in
 * the directory, as a default Channel writes it.
 *
 * --case runs one row of the write oracle's cases.txt (its README gives the
 * form of a row).  The Object is read from the Native file the row names
 * (a path relative to the directory of cases.txt), or built by the probe
 * under the case's name, and written through a YamlChan with the row's
 * settings and a sink function that records each line.  What C gives is
 * written to the directory:
 *
 *   <case>.asdf              the lines written, each followed by a newline,
 *                            when astWrite returns 1 with no error;
 *   <case>.readback.native   what a YamlChan with the same PreserveName
 *                            reads back from them, as a default Channel
 *                            writes it, or
 *   <case>.readback.error    the error that read gives;
 *   <case>.error             the error of the write: the C name of the
 *                            error code on its first line, then each
 *                            message the error reporting receives, one to
 *                            a line, from the first after any context
 *                            message that names the calling routine.
 *
 * A write that returns 0 with no error and no text gives no file.
 * The probe then writes the Object a second time and compares the Object's
 * Native dump before and after each write; a difference, a second write that
 * differs from the first, and text left in the sink by a failed write are
 * printed on standard output as lines starting "NOTE <case>:".
 * The outcome is printed as "OUTCOME <case> asdf|nothing|error", and the
 * probe exits 3 when it is not the row's expect= value, 0 when it is, and 2
 * when a file cannot be written, including the Native dump of the Object
 * read back.
 *
 * recapture_yamlchan_write_oracle.sh runs --dump and --case.
 */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ast.h"

/* ------------------------------------------------------------------------
 * Error capture.
 * ---------------------------------------------------------------------- */

#define MAXMSG 16
static char messages[ MAXMSG ][ 1024 ];
static int nmsg;
static int nreceived;

static void capture_err( int status_value, const char *message ) {
   (void) status_value;
   nreceived++;
   if( nreceived == 1 && !strncmp( message, "AST: Error", 10 ) ) return;
   if( nmsg < MAXMSG ) {
      snprintf( messages[ nmsg++ ], sizeof messages[ 0 ], "%s", message );
   }
}

static void reset_err( void ) {
   nmsg = 0;
   nreceived = 0;
}

static const struct {
   const char *name;
   int code;
} codes[] = {
   { "AST__ATTIN", AST__ATTIN },
   { "AST__BADAT", AST__BADAT },
   { "AST__BADBX", AST__BADBX },
   { "AST__BADNI", AST__BADNI },
   { "AST__BADNO", AST__BADNO },
   { "AST__BASDF", AST__BASDF },
   { "AST__BYAML", AST__BYAML },
   { "AST__INNCO", AST__INNCO },
   { "AST__INTER", AST__INTER },
   { "AST__INTRD", AST__INTRD },
   { "AST__KYCIR", AST__KYCIR },
   { "AST__LYAML", AST__LYAML },
   { "AST__MPGER", AST__MPGER },
   { "AST__MPKER", AST__MPKER },
   { "AST__MTRMT", AST__MTRMT },
   { "AST__NCPIN", AST__NCPIN },
   { "AST__NELIN", AST__NELIN },
   { "AST__NOMEM", AST__NOMEM },
   { "AST__NOTMP", AST__NOTMP },
   { "AST__NOYAML", AST__NOYAML },
   { "AST__OBJIN", AST__OBJIN },
   { "AST__PTRIN", AST__PTRIN },
   { "AST__TRNND", AST__TRNND },
   { "AST__ZOOMI", AST__ZOOMI },
};

static void print_code( FILE *fd, int code ) {
   size_t i;
   for( i = 0; i < sizeof codes / sizeof codes[ 0 ]; i++ ) {
      if( codes[ i ].code == code ) {
         fprintf( fd, "%s\n", codes[ i ].name );
         return;
      }
   }
   fprintf( fd, "%d\n", code );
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
 * The sink: each line a YamlChan writes, in order.
 * ---------------------------------------------------------------------- */

typedef struct {
   char **line;
   int n;
   int max;
} Lines;

static Lines sunk;

static void sink( const char *line ) {
   if( sunk.n == sunk.max ) {
      sunk.max = sunk.max ? 2*sunk.max : 256;
      sunk.line = realloc( sunk.line, sunk.max*sizeof( *sunk.line ) );
      if( !sunk.line ) exit( 2 );
   }
   sunk.line[ sunk.n++ ] = strdup( line );
}

/* Take the lines sunk so far, leaving the sink empty. */
static Lines take_lines( void ) {
   Lines result = sunk;
   sunk.line = NULL;
   sunk.n = 0;
   sunk.max = 0;
   return result;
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

/* ------------------------------------------------------------------------
 * Helpers for building Objects.
 * ---------------------------------------------------------------------- */

/* A FrameSet of two Frames joined by "map". The arguments are annulled. */
static AstObject *fs2( AstFrame *f1, AstMapping *map, AstFrame *f2 ) {
   AstFrameSet *fs = astFrameSet( f1, " " );
   astAddFrame( fs, AST__BASE, map, f2 );
   astAnnul( f1 );
   astAnnul( map );
   astAnnul( f2 );
   return (AstObject *) fs;
}

static AstFrame *pixel( int naxes ) {
   return astFrame( naxes, "Domain=PIXEL" );
}

static AstFrame *world( int naxes ) {
   return astFrame( naxes, "Domain=WORLD" );
}

static AstFrame *icrs( void ) {
   return (AstFrame *) astSkyFrame( "System=ICRS" );
}

/* "map" between plain Frames, as roundtrip_check of testyamlchan.c does. */
static AstObject *plain( AstMapping *map ) {
   return fs2( pixel( astGetI( map, "Nin" ) ), map,
               world( astGetI( map, "Nout" ) ) );
}

static AstObject *pixsky( AstMapping *map ) {
   return fs2( pixel( 2 ), map, icrs() );
}

static AstObject *skypix( AstMapping *map ) {
   return fs2( icrs(), map, pixel( 2 ) );
}

static AstObject *skysky( AstMapping *map ) {
   return fs2( icrs(), map, icrs() );
}

/* A CmpMap of "a" and "b", which are annulled. */
static AstMapping *cmp( AstMapping *a, AstMapping *b, int series ) {
   AstMapping *result = (AstMapping *) astCmpMap( a, b, series, " " );
   astAnnul( a );
   astAnnul( b );
   return result;
}

static AstMapping *inverted( AstMapping *map ) {
   astInvert( map );
   return map;
}

/* A series CmpMap of a ShiftMap and a rotation MatrixMap, an affine. */
static AstMapping *affine_component( void ) {
   double m[ 4 ] = { 0.6, -0.8, 0.8, 0.6 };
   double shift[ 2 ] = { 1.0, 2.0 };
   return cmp( (AstMapping *) astShiftMap( 2, shift, " " ),
               (AstMapping *) astMatrixMap( 2, 2, 0, m, " " ), 1 );
}

static AstMapping *shift1( double value ) {
   return (AstMapping *) astShiftMap( 1, &value, " " );
}

static AstMapping *zoom( int n, double factor ) {
   return (AstMapping *) astZoomMap( n, factor, " " );
}

static AstMapping *shiftn( int n, const double *shifts );

/* "frm" with the Symbol s<i>, the Unit m and the Label l<i> set on each
   axis i. */
static AstFrame *every_axis( AstFrame *frm ) {
   char attr[ 80 ];
   int i;
   for( i = 1; i <= astGetI( frm, "Naxes" ); i++ ) {
      snprintf( attr, sizeof( attr ), "Symbol(%d)=s%d,Unit(%d)=m,Label(%d)=l%d",
                i, i, i, i, i );
      astSet( frm, attr, " " );
   }
   return frm;
}

/* A FrameSet joining two Frames of "n" axes, each with every axis
   attribute set, by a ShiftMap. */
static AstObject *plain_many_axes( int n ) {
   double s[ 15 ];
   int i;
   for( i = 0; i < n; i++ ) s[ i ] = i + 1.0;
   return fs2( every_axis( pixel( n ) ), shiftn( n, s ), every_axis( world( n ) ) );
}

static AstMapping *shiftn( int n, const double *shifts ) {
   return (AstMapping *) astShiftMap( n, shifts, " " );
}

static AstMapping *matrix2( double a, double b, double c, double d ) {
   double m[ 4 ];
   m[ 0 ] = a;
   m[ 1 ] = b;
   m[ 2 ] = c;
   m[ 3 ] = d;
   return (AstMapping *) astMatrixMap( 2, 2, 0, m, " " );
}

/* A WinMap of n axes mapping [i, 2i+1] to [3i - 1, i*i + 4]. */
static AstMapping *winmap( int n ) {
   double ina[ 8 ], inb[ 8 ], outa[ 8 ], outb[ 8 ];
   int i;
   for( i = 0; i < n; i++ ) {
      ina[ i ] = i;
      inb[ i ] = 2*i + 1;
      outa[ i ] = 3*i - 1;
      outb[ i ] = i*i + 4;
   }
   return (AstMapping *) astWinMap( n, ina, inb, outa, outb, " " );
}

/* The rotation matrix of the fitswcs chain of testyamlchan.c, for a
   reference point (lon, lat) in degrees. */
static void sky_rotation( double lon, double lat, double rot[ 9 ] ) {
   double ca = cos( lon*AST__DD2R );
   double sa = sin( lon*AST__DD2R );
   double cd = cos( lat*AST__DD2R );
   double sd = sin( lat*AST__DD2R );
   rot[ 0 ] = ca*sd;
   rot[ 1 ] = -sa;
   rot[ 2 ] = ca*cd;
   rot[ 3 ] = sa*sd;
   rot[ 4 ] = ca;
   rot[ 5 ] = sa*cd;
   rot[ 6 ] = -cd;
   rot[ 7 ] = 0.0;
   rot[ 8 ] = sd;
}

/* SphMap (inverted), MatrixMap, SphMap: a spherical rotation, the matrix
   scaled by "scale". */
static AstMapping *rotation( double scale ) {
   double rot[ 9 ];
   int i;
   sky_rotation( 270.0, 64.6023730065, rot );
   for( i = 0; i < 9; i++ ) rot[ i ] *= scale;
   return cmp( cmp( (AstMapping *) astSphMap( "Invert=1" ),
                    (AstMapping *) astMatrixMap( 3, 3, 0, rot, " " ), 1 ),
               (AstMapping *) astSphMap( " " ), 1 );
}

/* The divide of test_divide_roundtrip generalised to n axes: a fork
   PermMap, A and B in parallel, an interleaving PermMap and n MathMaps
   "q" of (p, r) in parallel.  A is a PermMap that copies its inputs, or
   with "cyclic" one that rotates them, and "ainv" inverts it inside the
   parallel CmpMap. */
static AstMapping *divide( int n, const char *q, int cyclic, int ainv ) {
   AstMapping *abmap;
   AstMapping *divmap;
   AstMapping *forkmap;
   AstMapping *intrlvmap;
   AstMapping *mapa;
   AstMapping *mapb;
   AstMapping *mm;
   const char *fwd[ 1 ];
   static const char *inv[] = { "p", "r" };
   int a_inperm[ 4 ], a_outperm[ 4 ], b_perm[ 4 ], fork_perm[ 8 ];
   int intrlv_inperm[ 8 ], intrlv_outperm[ 8 ];
   int i;

   fwd[ 0 ] = q;
   for( i = 0; i < n; i++ ) {
      fork_perm[ i ] = i + 1;
      fork_perm[ n + i ] = i + 1;
      a_outperm[ i ] = cyclic ? ( i + 1 ) % n + 1 : i + 1;
      a_inperm[ ( a_outperm[ i ] ) - 1 ] = i + 1;
      b_perm[ i ] = 1;
      intrlv_outperm[ 2*i ] = i + 1;
      intrlv_outperm[ 2*i + 1 ] = n + i + 1;
      intrlv_inperm[ i ] = 2*i + 1;
      intrlv_inperm[ n + i ] = 2*i + 2;
   }
   forkmap = (AstMapping *) astPermMap( n, NULL, 2*n, fork_perm, NULL, " " );
   mapa = (AstMapping *) astPermMap( n, a_inperm, n, a_outperm, NULL, " " );
   if( ainv ) astInvert( mapa );
   mapb = (AstMapping *) astPermMap( n, b_perm, n, b_perm, NULL, " " );
   abmap = cmp( mapa, mapb, 0 );
   intrlvmap = (AstMapping *) astPermMap( 2*n, intrlv_inperm, 2*n,
                                          intrlv_outperm, NULL, " " );
   divmap = NULL;
   for( i = 0; i < n; i++ ) {
      mm = (AstMapping *) astMathMap( 2, 1, 1, fwd, 2, inv,
                                      "simpfi=0,simpif=0" );
      divmap = divmap ? cmp( divmap, mm, 0 ) : mm;
   }
   return cmp( cmp( cmp( forkmap, abmap, 1 ), intrlvmap, 1 ), divmap, 1 );
}

/* A two-axis divide of "a" by "b", in the form of divide(): a fork
   PermMap, "a" and "b" in parallel, an interleaving PermMap and two
   MathMaps "q=p/r" in parallel. "hide" makes the direction of an operand
   one that its own Invert attribute does not show: 1 has the parallel
   CmpMap use "a" inverted while "a" is left uninverted, 2 does the same
   with "b", and 3 has the chain use the parallel CmpMap inverted while it
   is left uninverted. */
static AstMapping *divide_of( AstMapping *a, AstMapping *b, int hide ) {
   AstMapping *abmap;
   AstMapping *t1;
   const char *fwd[ 1 ] = { "q=p/r" };
   static const char *inv[] = { "p", "r" };
   int fork_perm[ 4 ] = { 1, 2, 1, 2 };
   int intrlv_perm[ 4 ] = { 1, 3, 2, 4 };

   if( hide == 1 ) astInvert( a );
   if( hide == 2 ) astInvert( b );
   abmap = (AstMapping *) astCmpMap( a, b, 0, " " );
   if( hide == 1 ) astInvert( a );
   if( hide == 2 ) astInvert( b );
   astAnnul( a );
   astAnnul( b );
   if( hide == 3 ) astInvert( abmap );
   t1 = (AstMapping *) astCmpMap( astPermMap( 2, NULL, 4, fork_perm, NULL, " " ),
                                  abmap, 1, " " );
   if( hide == 3 ) astInvert( abmap );
   astAnnul( abmap );
   return cmp( cmp( t1, (AstMapping *) astPermMap( 4, intrlv_perm, 4,
                                                   intrlv_perm, NULL, " " ), 1 ),
               cmp( (AstMapping *) astMathMap( 2, 1, 1, fwd, 2, inv,
                                               "simpfi=0,simpif=0" ),
                    (AstMapping *) astMathMap( 2, 1, 1, fwd, 2, inv,
                                               "simpfi=0,simpif=0" ), 0 ),
               1 );
}

/* A two-axis divide of a ZoomMap by a ShiftMap in the form of divide_of(),
   but with the fork PermMap "fork_perm" and the interleaving PermMap
   "intrlv_perm" (its own inverse permutation). */
static AstMapping *divide_permuted( const int fork_perm[ 4 ],
                                    const int intrlv_perm[ 4 ] ) {
   double s2[ 2 ] = { 3.0, 5.0 };
   const char *fwd[ 1 ] = { "q=p/r" };
   static const char *inv[] = { "p", "r" };
   AstMapping *abmap = cmp( zoom( 2, 2.0 ), shiftn( 2, s2 ), 0 );
   AstMapping *t1 = cmp( (AstMapping *) astPermMap( 2, NULL, 4, fork_perm, NULL, " " ),
                         abmap, 1 );
   return cmp( cmp( t1, (AstMapping *) astPermMap( 4, intrlv_perm, 4,
                                                   intrlv_perm, NULL, " " ), 1 ),
               cmp( (AstMapping *) astMathMap( 2, 1, 1, fwd, 2, inv,
                                               "simpfi=0,simpif=0" ),
                    (AstMapping *) astMathMap( 2, 1, 1, fwd, 2, inv,
                                               "simpfi=0,simpif=0" ), 0 ),
               1 );
}

/* The lines of an ASDF document holding a one-axis divide, as the YAML
   corpus row "divide" holds it. */
static const char *divide_doc[] = {
   "#ASDF 1.0.0",
   "#ASDF_STANDARD 1.6.0",
   "%YAML 1.1",
   "%TAG ! tag:stsci.edu:asdf/",
   "--- !core/asdf-1.1.0",
   "wcs: !<tag:stsci.edu:gwcs/wcs-1.4.0>",
   "  name: ''",
   "  steps:",
   "  - !<tag:stsci.edu:gwcs/step-1.3.0>",
   "    frame: !<tag:stsci.edu:gwcs/frame-1.2.0>",
   "      name: pixel",
   "    transform: !transform/divide-1.2.0",
   "      forward:",
   "      - !transform/shift-1.2.0",
   "        offset: 4.0",
   "      - !transform/scale-1.2.0",
   "        factor: 2.5",
   "  - !<tag:stsci.edu:gwcs/step-1.3.0>",
   "    frame: !<tag:stsci.edu:gwcs/frame-1.2.0>",
   "      name: world",
   "    transform: null",
   "...",
   NULL
};
static int divide_doc_line;

static const char *divide_doc_source( void ) {
   return divide_doc[ divide_doc_line ] ? divide_doc[ divide_doc_line++ ] : NULL;
}

/* The Mapping a YamlChan reads from divide_doc, inverted. The Mapping
   carries the summary of the divide that the reader attaches. */
static AstMapping *divide_read_inverted( void ) {
   AstFrameSet *fs;
   AstMapping *map;
   AstYamlChan *ch;

   divide_doc_line = 0;
   ch = astYamlChan( divide_doc_source, NULL, " " );
   fs = (AstFrameSet *) astRead( ch );
   astAnnul( ch );
   if( !fs ) return NULL;
   map = astGetMapping( fs, AST__BASE, AST__CURRENT );
   astAnnul( fs );
   astInvert( map );
   return map;
}

/* The FrameSet test_fitswcs_imaging_handbuilt builds. */
static AstFrameSet *fitswcs_handbuilt( void ) {
   AstFrame *pixfrm;
   AstFrameSet *fs;
   AstMapping *map;
   AstMapping *parts[ 8 ];
   AstMapping *tmp;
   AstSkyFrame *skyfrm;
   double cdelt[ 2 ] = { 1.5277777777777777e-05, 1.5277777777777777e-05 };
   double crval[ 2 ] = { 270.0, 64.6023730065 };
   double negcrpix[ 2 ] = { -12099.5, 88700.5 };
   double pc[ 4 ] = { 1.0, 0.0, -0.0, 1.0 };
   double rot[ 9 ];
   int i;

   sky_rotation( crval[ 0 ], crval[ 1 ], rot );

   parts[ 0 ] = (AstMapping *) astShiftMap( 2, negcrpix, " " );
   parts[ 1 ] = (AstMapping *) astMatrixMap( 2, 2, 0, pc, " " );
   parts[ 2 ] = (AstMapping *) astMatrixMap( 2, 2, 1, cdelt, " " );
   parts[ 3 ] = (AstMapping *) astZoomMap( 2, AST__DD2R, " " );
   parts[ 4 ] = (AstMapping *) astWcsMap( 2, AST__TAN, 1, 2, "Invert=1" );
   parts[ 5 ] = (AstMapping *) astSphMap( "Invert=1" );
   parts[ 6 ] = (AstMapping *) astMatrixMap( 3, 3, 0, rot, " " );
   parts[ 7 ] = (AstMapping *) astSphMap( " " );

   map = astClone( parts[ 0 ] );
   for( i = 1; i < 8; i++ ) {
      tmp = (AstMapping *) astCmpMap( map, parts[ i ], 1, " " );
      astAnnul( map );
      map = tmp;
   }
   for( i = 0; i < 8; i++ ) {
      astAnnul( parts[ i ] );
   }

   pixfrm = astFrame( 2, "Domain=PIXEL" );
   skyfrm = astSkyFrame( "System=ICRS" );
   fs = astFrameSet( pixfrm, " " );
   astAddFrame( fs, AST__BASE, map, skyfrm );
   astAnnul( pixfrm );
   astAnnul( skyfrm );
   astAnnul( map );
   return fs;
}

/* The FrameSet test_divide_roundtrip builds. */
static AstFrameSet *divide_handbuilt( void ) {
   AstCmpMap *abmap;
   AstCmpMap *divmap;
   AstCmpMap *t1;
   AstCmpMap *t2;
   AstFrame *frm_in;
   AstFrame *frm_out;
   AstFrameSet *divfs;
   AstMathMap *mm1d;
   AstMapping *divide_mapping;
   AstPermMap *forkmap;
   AstPermMap *intrlvmap;
   AstPermMap *mapa;
   AstPermMap *mapb;
   static const char *fwd1d[] = { "q=p/r" };
   static const char *inv1d[] = { "p", "r" };
   int fork_perm[ 6 ] = { 1, 2, 3, 1, 2, 3 };
   int a_outperm[ 3 ] = { 1, 2, 3 };
   int a_inperm[ 3 ] = { 1, 2, 3 };
   int b_outperm[ 3 ] = { 1, 1, 1 };
   int b_inperm[ 3 ] = { 1, 1, 1 };
   int intrlv_outperm[ 6 ] = { 1, 4, 2, 5, 3, 6 };
   int intrlv_inperm[ 6 ] = { 1, 3, 5, 2, 4, 6 };
   int i;

   forkmap = astPermMap( 3, NULL, 6, fork_perm, NULL, " " );
   mapa = astPermMap( 3, a_inperm, 3, a_outperm, NULL, " " );
   mapb = astPermMap( 3, b_inperm, 3, b_outperm, NULL, " " );
   abmap = astCmpMap( (AstMapping *) mapa, (AstMapping *) mapb, 0, " " );
   mapa = astAnnul( mapa );
   mapb = astAnnul( mapb );
   intrlvmap = astPermMap( 6, intrlv_inperm, 6, intrlv_outperm, NULL, " " );

   divmap = NULL;
   for( i = 0; i < 3 && astOK; i++ ) {
      mm1d = astMathMap( 2, 1, 1, fwd1d, 2, inv1d, "simpfi=0,simpif=0" );
      if( divmap == NULL ) {
         divmap = (AstCmpMap *) mm1d;
      } else {
         AstCmpMap *tmp = astCmpMap( (AstMapping *) divmap, (AstMapping *) mm1d, 0, " " );
         divmap = astAnnul( divmap );
         mm1d = astAnnul( mm1d );
         divmap = tmp;
      }
   }

   t1 = astCmpMap( (AstMapping *) forkmap, (AstMapping *) abmap, 1, " " );
   t2 = astCmpMap( (AstMapping *) t1, (AstMapping *) intrlvmap, 1, " " );
   divide_mapping = (AstMapping *) astCmpMap( (AstMapping *) t2, (AstMapping *) divmap, 1, " " );
   astAnnul( forkmap );
   astAnnul( abmap );
   astAnnul( intrlvmap );
   astAnnul( divmap );
   astAnnul( t1 );
   astAnnul( t2 );

   frm_in = astFrame( 3, "Domain=PIXEL" );
   frm_out = astFrame( 3, "Domain=PROJ" );
   divfs = astFrameSet( frm_in, " " );
   astAddFrame( divfs, AST__BASE, divide_mapping, frm_out );
   astAnnul( frm_in );
   astAnnul( frm_out );
   astAnnul( divide_mapping );
   return divfs;
}

/* ------------------------------------------------------------------------
 * The parameterised families of Objects.
 * ---------------------------------------------------------------------- */

/* Each sky projection, with the projection parameters it is given (on the
   latitude axis, which is axis 2 for these WcsMaps). */
static const struct {
   const char *name;
   int type;
   const char *pv;
} projections[] = {
   { "tan", AST__TAN, " " },
   { "air", AST__AIR, "PV2_1=45.0" },
   { "sin", AST__SIN, "PV2_1=0.1,PV2_2=0.2" },
   { "szp", AST__SZP, "PV2_1=2.0,PV2_2=10.0,PV2_3=60.0" },
   { "stg", AST__STG, " " },
   { "zea", AST__ZEA, " " },
   { "arc", AST__ARC, " " },
   { "azp", AST__AZP, "PV2_1=2.0,PV2_2=30.0" },
   { "hpx", AST__HPX, "PV2_1=4.0,PV2_2=3.0" },
   { "xph", AST__XPH, " " },
   { "coe", AST__COE, "PV2_1=45.0,PV2_2=10.0" },
   { "cod", AST__COD, "PV2_1=45.0,PV2_2=10.0" },
   { "coo", AST__COO, "PV2_1=45.0,PV2_2=10.0" },
   { "cop", AST__COP, "PV2_1=45.0,PV2_2=10.0" },
   { "cea", AST__CEA, "PV2_1=0.5" },
   { "cyp", AST__CYP, "PV2_1=1.5,PV2_2=0.8" },
   { "mer", AST__MER, " " },
   { "car", AST__CAR, " " },
   { "bon", AST__BON, "PV2_1=30.0" },
   { "pco", AST__PCO, " " },
   { "ait", AST__AIT, " " },
   { "mol", AST__MOL, " " },
   { "par", AST__PAR, " " },
   { "sfl", AST__SFL, " " },
   { "csc", AST__CSC, " " },
   { "qsc", AST__QSC, " " },
   { "tsc", AST__TSC, " " },
   { "zpn", AST__ZPN, "PV2_1=1.0,PV2_3=0.5" },
   { "ncp", AST__NCP, " " },
   { "gls", AST__GLS, " " },
   { "tpn", AST__TPN, " " },
};
#define NPROJ ( (int) ( sizeof projections / sizeof projections[ 0 ] ) )

/* A WcsMap of the projection, inverted so that it goes from pixel to sky. */
static AstMapping *pix2sky( int iproj ) {
   AstMapping *map = (AstMapping *) astWcsMap( 2, projections[ iproj ].type,
                                               1, 2, "%s",
                                               projections[ iproj ].pv );
   return inverted( map );
}

/* Numbers written by the writer, as the offset of a ShiftMap and the first
   element of a MatrixMap, each between plain Frames. */
static const struct {
   const char *name;
   double value;
} values[] = {
   { "bad", AST__BAD },
   { "nan", 0.0 },        /* set to NaN in value_of */
   { "inf", 0.0 },        /* set to +infinity in value_of */
   { "minus-inf", 0.0 },  /* set to -infinity in value_of */
   { "minus-zero", -0.0 },
   { "1e20", 1e20 },
   { "1e-20", 1e-20 },
   { "1e15", 1e15 },
   { "1e16", 1e16 },
   { "1e300", 1e300 },
   { "denormal", 4.9406564584124654e-324 },
   { "0.1", 0.1 },
   { "integer", 3.0 },
   { "large-integer", 123456789012345678.0 },
   { "third", 1.0/3.0 },
   { "negative", -2.5 },
   { "hundred-thousand", 100000.0 },
};
#define NVALUE ( (int) ( sizeof values / sizeof values[ 0 ] ) )

static double value_of( int ivalue ) {
   if( !strcmp( values[ ivalue ].name, "nan" ) ) return nan( "" );
   if( !strcmp( values[ ivalue ].name, "inf" ) ) return INFINITY;
   if( !strcmp( values[ ivalue ].name, "minus-inf" ) ) return -INFINITY;
   return values[ ivalue ].value;
}

/* Strings written by the writer. */
static const struct {
   const char *name;
   const char *value;
} strings[] = {
   { "empty", "" },
   { "colon", "a:b" },
   { "colon-space", "a: b" },
   { "hash", "#a" },
   { "space-hash", "a #b" },
   { "single-quote", "it's" },
   { "double-quote", "say \"hi\"" },
   { "leading-spaces", "  lead" },
   { "trailing-spaces", "trail  " },
   { "non-ascii", "\xc3\x85ngstr\xc3\xb6m \xce\xbcm" },
   { "number", "12" },
   { "long-words", "a long value of more than eighty characters, written "
                   "with spaces so that a YAML emitter may fold it in two" },
   { "long-word", "AVeryLongValueOfMoreThanEightyCharactersWrittenWithNo"
                  "SpacesSoThatNoYAMLEmitterCanFoldIt" },
};
#define NSTRING ( (int) ( sizeof strings / sizeof strings[ 0 ] ) )

/* The attributes the strings are given: Domain, Label(1), Symbol(1) and
   Unit(1) of the only Frame of a FrameSet, the ID of a ZoomMap written
   alone (a FrameSet holds a copy of its Mapping, and a copy has no ID),
   and the Ident of a ZoomMap between plain Frames. */
static const char *string_attributes[] = {
   "domain", "label", "symbol", "unit", "id", "ident"
};
#define NSTRATT ( (int) ( sizeof string_attributes / sizeof string_attributes[ 0 ] ) )

static AstObject *string_object( const char *att, const char *value ) {
   AstFrame *frame;
   AstMapping *map;
   AstObject *fs;
   if( !strcmp( att, "id" ) ) {
      map = zoom( 1, 2.0 );
      astSetC( map, "ID", value );
      return (AstObject *) map;
   }
   if( !strcmp( att, "ident" ) ) {
      map = zoom( 1, 2.0 );
      astSetC( map, "Ident", value );
      return plain( map );
   }
   frame = astFrame( 2, "Domain=PIXEL,Symbol(2)=b,Unit(2)=b,Label(2)=b,"
                     "Symbol(1)=a,Unit(1)=a,Label(1)=a" );
   if( !strcmp( att, "domain" ) ) astSetC( frame, "Domain", value );
   if( !strcmp( att, "label" ) ) astSetC( frame, "Label(1)", value );
   if( !strcmp( att, "symbol" ) ) astSetC( frame, "Symbol(1)", value );
   if( !strcmp( att, "unit" ) ) astSetC( frame, "Unit(1)", value );
   fs = (AstObject *) astFrameSet( frame, " " );
   astAnnul( frame );
   return fs;
}

/* SkyFrame systems, and the attributes each is given in turn. */
static const char *full_systems[] = {
   "ICRS", "FK5", "FK4", "FK4-NO-E", "ECLIPTIC", "AZEL"
};
#define NFULLSYS ( (int) ( sizeof full_systems / sizeof full_systems[ 0 ] ) )
static const char *other_systems[] = {
   "GALACTIC", "SUPERGALACTIC", "J2000", "GAPPT", "HELIOECLIPTIC", "UNKNOWN"
};
#define NOTHERSYS ( (int) ( sizeof other_systems / sizeof other_systems[ 0 ] ) )
static const struct {
   const char *name;
   const char *attributes;
} sky_variants[] = {
   { "plain", " " },
   { "epoch", "Epoch=2020.5" },
   { "equinox", "Equinox=2010.0" },
   { "observer", "ObsLat=19.8,ObsLon=-155.5,ObsAlt=4200" },
   { "all", "Epoch=2020.5,Equinox=2010.0,ObsLat=19.8,ObsLon=-155.5,ObsAlt=4200" },
   { "obslat", "ObsLat=19.8" },
};
#define NSKYVAR ( (int) ( sizeof sky_variants / sizeof sky_variants[ 0 ] ) )

/* Lower-case copy of "text" in a static buffer. */
static const char *lower( const char *text ) {
   static char buf[ 64 ];
   size_t i;
   for( i = 0; text[ i ] && i < sizeof buf - 1; i++ ) {
      buf[ i ] = ( text[ i ] >= 'A' && text[ i ] <= 'Z' ) ? text[ i ] - 'A' + 'a'
                                                         : text[ i ];
   }
   buf[ i ] = 0;
   return buf;
}

/* A PolyMap of one input and output with "n" coefficients, of powers 0 to
   n-1, whose values are 1.5 times their power plus 0.25.  As size-poly-<n>
   it is written between plain Frames, and as size-poly-<n>-dom<m> the
   Domain of the first Frame has m more characters, which moves the text
   that follows the Frame's name by m bytes. */
static AstMapping *size_poly( int n ) {
   double *c = malloc( 3*n*sizeof( *c ) );
   AstMapping *map;
   int i;
   for( i = 0; i < n; i++ ) {
      c[ 3*i ] = 1.5*i + 0.25;
      c[ 3*i + 1 ] = 1;
      c[ 3*i + 2 ] = i;
   }
   map = (AstMapping *) astPolyMap( 1, 1, n, c, 0, NULL, " " );
   free( c );
   return map;
}

/* A series CmpMap of "n" one-dimensional ShiftMaps and ZoomMaps in turn,
   each new one added after the CmpMap of the ones before.  As
   size-chain-<n> it is written between plain Frames. */
static AstMapping *size_chain( int n ) {
   AstMapping *map;
   int i;
   map = shift1( 0.5 );
   for( i = 1; i < n; i++ ) {
      map = cmp( map, ( i % 2 ) ? zoom( 1, i + 2.0 ) : shift1( i + 0.5 ), 1 );
   }
   return map;
}

/* ------------------------------------------------------------------------
 * The Objects the probe builds, by name.
 * ---------------------------------------------------------------------- */

static const char *fixed_names[] = {
   /* The Objects testyamlchan.c builds and writes. */
   "tyc-fitswcs-handbuilt", "tyc-divide-handbuilt", "tyc-sphmap",
   "tyc-affine", "tyc-cheby-1d", "tyc-cheby-2d-separable",
   "tyc-cheby-2d-cross", "tyc-poly-const", "tyc-earthlocation",
   "tyc-specframe", "tyc-azp", "tyc-szp",

   "unitmap-1", "unitmap-2", "unitmap-3", "unitmap-2-inverted",
   "plain-unitmap-2", "pixsky-unitmap", "skysky-unitmap", "skypix-unitmap",

   "zoommap-1", "zoommap-3", "zoommap-1-inverted", "zoommap-3-inverted",
   "zoommap-1-dd2r", "zoommap-1-dr2d", "zoommap-1-dd2r-inverted",
   "zoommap-1-dr2d-inverted", "zoommap-2-dd2r", "zoommap-1-dd2r-id",
   "plain-zoommap-2-dd2r", "plain-zoommap-1-inverted", "pixsky-zoommap-2",
   "skypix-zoommap-2", "zoommap-0", "zoommap-6-dd2r", "zoommap-5-dr2d-inverted",
   "zoommap-4-inverted-id",

   "plain-zoommap-dr2d-dd2r", "plain-concatenate-of-compose-with-unitmap",
   "pixsky-parallel-zoommaps", "skypix-parallel-shiftmaps",
   "plain-permmap-constants", "plain-permmap-cycle-3",

   "shiftmap-1", "shiftmap-3", "shiftmap-1-inverted", "shiftmap-3-inverted",
   "plain-shiftmap-3", "pixsky-shiftmap-2", "shiftmap-0", "shiftmap-8",
   "shiftmap-8-inverted-id",

   "winmap-1", "winmap-2", "winmap-3", "winmap-4", "winmap-1-inverted",
   "winmap-2-inverted", "plain-winmap-3", "pixsky-winmap-2",
   "skypix-winmap-2", "winmap-0", "winmap-7", "winmap-8", "winmap-7-inverted-id",
   "winmap-1-zero-scale",

   "matrixmap-2x2-full", "matrixmap-2x2-diagonal", "matrixmap-2x2-unit",
   "matrixmap-3x3", "matrixmap-2in-3out", "matrixmap-2x2-full-inverted",
   "matrixmap-2x2-diagonal-inverted", "pixsky-matrixmap-2x2",
   "skypix-matrixmap-2x2", "matrixmap-2x2-singular-inverted",
   "plain-matrixmap-2x2-singular-inverted",

   "permmap-swap", "permmap-cycle-3", "permmap-duplicate",
   "permmap-one-constant", "permmap-constants", "permmap-single-constant",
   "permmap-all-constant", "permmap-bad-output", "permmap-swap-inverted",
   "permmap-one-constant-inverted", "permmap-drop", "plain-permmap-one-constant",
   "permmap-one-output", "permmap-no-inputs", "plain-permmap-more-outputs",

   "polymap-1d", "polymap-1d-inverse", "polymap-1d-inverted",
   "polymap-2in-1out", "polymap-2in-2out", "polymap-2in-2out-inverse",
   "polymap-1in-2out", "polymap-2out-empty-output", "polymap-constant-2in",
   "polymap-3in-1out", "polymap-1in-3out", "polymap-iterinverse",
   "polymap-inverse-only", "plain-polymap-2in-2out",

   "chebymap-1d", "chebymap-2d", "chebymap-1d-inverse", "chebymap-2in-1out",
   "chebymap-1d-inverted", "chebymap-3in-1out",

   "wcsmap-tan-sky2pix", "skypix-wcsmap-tan", "wcsmap-azp-default",
   "wcsmap-sin-default", "wcsmap-tan-3axis", "wcsmap-tan-3axis-lon3-lat1",
   "wcsmap-azp-3axis", "wcsmap-tan-swapped", "plain-wcsmap-tan",
   "plain-wcsmap-tan-3axis", "pixsky-wcsmap-tan-swapped",
   "plain-wcsmap-tan-3axis-lon2-lat3", "plain-wcsmap-tan-3axis-lon3-lat1",
   "plain-wcsmap-zpn", "skysky-wcsmap-zpn",

   "sphmap", "sphmap-inverted", "skycart-sphmap", "plain-sphmap-inverted",

   "rotate3d", "skysky-rotate3d", "rotate3d-unit-matrix",
   "rotate3d-not-rotation", "skysky-rotate3d-not-rotation",
   "rotate3d-in-chain", "skyconvert-fk5-galactic",

   "tranmap", "tranmap-inverted", "tranmap-id", "tranmap-unwritable-forward",
   "tranmap-unwritable-inverse", "tranmap-nested", "tranmap-permmap",
   "plain-tranmap",

   "cmpmap-series", "cmpmap-parallel", "cmpmap-nested-left",
   "cmpmap-nested-right", "cmpmap-parallel-in-series",
   "cmpmap-series-in-parallel", "cmpmap-component-inverted",
   "cmpmap-inverted", "cmpmap-id", "cmpmap-unwritable", "cmpmap-with-unitmap",
   "plain-cmpmap-with-unitmap", "plain-cmpmap-series", "cmpmap-only-unitmaps",
   "plain-cmpmap-only-unitmaps", "pixsky-cmpmap-only-unitmaps",

   "affine-bare", "affine-inverted-matrix", "affine-in-chain", "affine-shift-first",
   "affine-3d", "affine-parallel", "affine-inverted-cmpmap", "affine-two",
   "pixsky-affine", "plain-affine-in-chain", "plain-affine-parallel",
   "affine-singular-inverted-matrix", "plain-affine-singular-inverted-matrix",

   "divide-bare", "divide-2d", "divide-1d", "divide-wrong-expression",
   "divide-a-inverted", "divide-in-chain", "plain-divide-2d",
   "divide-unwritable-a", "divide-unwritable-b", "plain-divide-unwritable-a",
   "plain-divide-unwritable-b", "divide-unwritable-inverse",
   "plain-divide-unwritable-inverse", "divide-hidden-a", "divide-hidden-b",
   "divide-hidden-ab", "plain-divide-hidden-a", "plain-divide-hidden-b",
   "plain-divide-hidden-ab", "divide-inverted", "plain-divide-inverted",
   "divide-wrong-fork", "divide-wrong-interleave",
   "divide-in-chain-unwritable-a",

   "rotate3d-parallel", "rotate3d-inverted", "rotate3d-parallel-sphmaps-reversed",
   "simplify-named-compose-one-left", "simplify-named-inner-compose",
   "simplify-tranmap-zooms", "simplify-parallel-tranmap-zoom",
   "simplify-tranmap-affine",
   "affine-parallel-3-outputs",
   "affine-inverted-matrix-in-chain", "affine-in-chain-id", "affine-bare-id",
   "affine-parallel-chain-named", "notasdf-affine-in-parallel",
   "notasdf-stops-at-tranmap", "notasdf-component-affine",
   "notasdf-component-affine-reset",
   "ident-rotate3d-outer", "ident-rotate3d-own", "ident-affine-outer",
   "conversion-inverse-sky", "conversion-inverse-identity",
   "conversion-inverse-named-concatenate",
   "simplify-tranmap-zoom-compose-inverse",

   "frame-1", "frame-2", "frame-3", "frame-2-nodomain", "frame-2-symbols",
   "frame-2-units", "frame-2-labels", "frame-3-all", "frame-3-partial",
   "frame-11", "frame-15", "plain-frame-11", "plain-frame-15",
   "skyframe-permuted", "pixsky-skyframe-permuted",

   "specframe", "timeframe", "cmpframe", "box", "fluxframe",
   "mathmap", "lutmap", "plain-mathmap", "pixsky-mathmap", "skysky-mathmap",
   "plain-lutmap", "skysky-lutmap",
   "plain-specframe-middle", "plain-timeframe-middle",
   "skysky-specframe-middle", "skysky-timeframe-middle",
   "plain-cmpframe-middle", "skysky-cmpframe-middle", "plain-box-middle",
   "skysky-box-middle", "fs-specframe-only", "plain-specframe-last",

   "fs1-frame", "fs1-sky", "fs1-frame-3", "fs1-frame-1-axis", "fs4", "fs4-current-3", "fs4-base-2",
   "fs4-reversed", "fs4-base-3-current-1", "fs-tree",
   "fs-helioecliptic-base", "fs-helioecliptic-current",
   "fs-unknown-base", "fs-unknown-current",
   "fs-merged-reversed-link", "fs-region-then-up", "fs-variants",
   "fs-variants-other",
   "simplify-compose-one-left-inverse",
   "simplify-compose-one-left-ident", "simplify-tranmap-affine-affine",
   "fs-tree-reversed", "fs-tree-deep",
   "matrixmap-diag-zero-inverted", "plain-matrixmap-diag-zero-inverted",
   "plain-affine-diag-zero-inverted", "plain-matrixmap-diag-zero",

   "names-none", "names-id", "names-ident", "names-both",

   "notasdf-affine-after-inverted-write", "notasdf-component-after-write",
   "ident-affine-after-write", "repeated-matrixmap",
   "fitswcs-imaging-inverted",

   "size-poly-1639", "size-poly-1640", "size-poly-1641", "size-poly-1642",
   "size-poly-1700", "size-poly-1700-dom4", "size-poly-1650-dom7",
   "size-poly-5000", "size-chain-120",
};
#define NFIXED ( (int) ( sizeof fixed_names / sizeof fixed_names[ 0 ] ) )

/* Call "fn" with the name of each Object the probe builds. */
static void for_each_name( void (*fn)( const char * ) ) {
   char name[ 128 ];
   int i, j;
   for( i = 0; i < NFIXED; i++ ) fn( fixed_names[ i ] );
   for( i = 0; i < NPROJ; i++ ) {
      snprintf( name, sizeof name, "wcsmap-%s", projections[ i ].name );
      fn( name );
      snprintf( name, sizeof name, "pixsky-wcsmap-%s", projections[ i ].name );
      fn( name );
   }
   for( i = 0; i < NVALUE; i++ ) {
      snprintf( name, sizeof name, "value-%s-shift", values[ i ].name );
      fn( name );
      snprintf( name, sizeof name, "value-%s-matrix", values[ i ].name );
      fn( name );
   }
   for( i = 0; i < NSTRING; i++ ) {
      for( j = 0; j < NSTRATT; j++ ) {
         snprintf( name, sizeof name, "string-%s-%s", strings[ i ].name,
                   string_attributes[ j ] );
         fn( name );
      }
   }
   for( i = 0; i < NFULLSYS; i++ ) {
      for( j = 0; j < NSKYVAR; j++ ) {
         snprintf( name, sizeof name, "skyframe-%s-%s",
                   lower( full_systems[ i ] ), sky_variants[ j ].name );
         fn( name );
      }
   }
   for( i = 0; i < NOTHERSYS; i++ ) {
      snprintf( name, sizeof name, "skyframe-%s-plain",
                lower( other_systems[ i ] ) );
      fn( name );
   }
   for( i = 0; i < NFULLSYS; i++ ) {
      snprintf( name, sizeof name, "fs1-skyframe-%s-all", lower( full_systems[ i ] ) );
      fn( name );
   }
}

/* A 4-Frame FrameSet: PIXEL -ShiftMap-> FOCAL -ZoomMap-> IWC
   -WcsMap(TAN, inverted)-> ICRS. */
static AstFrameSet *fs4( void ) {
   AstFrameSet *fs;
   double shifts[ 2 ] = { -10.5, 20.25 };
   fs = astFrameSet( pixel( 2 ), " " );
   astAddFrame( fs, AST__CURRENT, shiftn( 2, shifts ),
                astFrame( 2, "Domain=FOCAL" ) );
   astAddFrame( fs, AST__CURRENT, zoom( 2, 0.001 ),
                astFrame( 2, "Domain=IWC" ) );
   astAddFrame( fs, AST__CURRENT, inverted( (AstMapping *) astWcsMap( 2, AST__TAN, 1, 2, " " ) ),
                icrs() );
   return fs;
}

/* "frame" between two "outer" Frames of the same kind, joined by UnitMaps
   (or for a 1-D frame between SkyFrames, PermMaps). */
static AstObject *middle( AstFrame *frame, int sky ) {
   AstFrameSet *fs;
   AstMapping *m1, *m2;
   double zero = 0.0;
   int naxes = astGetI( frame, "Naxes" );
   int in1[ 2 ] = { 1, -1 };
   int out1[ 1 ] = { 1 };
   int in2[ 1 ] = { 1 };
   int out2[ 2 ] = { 1, -1 };
   if( sky ) {
      fs = astFrameSet( icrs(), " " );
   } else {
      fs = astFrameSet( pixel( naxes ), " " );
   }
   if( sky && naxes == 1 ) {
      m1 = (AstMapping *) astPermMap( 2, in1, 1, out1, &zero, " " );
      m2 = (AstMapping *) astPermMap( 1, in2, 2, out2, &zero, " " );
   } else {
      m1 = (AstMapping *) astUnitMap( naxes, " " );
      m2 = (AstMapping *) astUnitMap( naxes, " " );
   }
   astAddFrame( fs, AST__CURRENT, m1, frame );
   astAddFrame( fs, AST__CURRENT, m2, sky ? icrs() : world( naxes ) );
   astAnnul( m1 );
   astAnnul( m2 );
   astAnnul( frame );
   return (AstObject *) fs;
}

static AstFrame *box2( void ) {
   double p1[ 2 ] = { 0.0, 0.0 };
   double p2[ 2 ] = { 1.0, 2.0 };
   AstFrame *frame = pixel( 2 );
   AstFrame *box = (AstFrame *) astBox( frame, 1, p1, p2, NULL, " " );
   astAnnul( frame );
   return box;
}

static AstFrame *cmpframe( void ) {
   return (AstFrame *) astCmpFrame( astSpecFrame( " " ), astTimeFrame( " " ), " " );
}

static AstMapping *mathmap2( void ) {
   static const char *fwd[] = { "y1=x1+x2", "y2=x1-x2" };
   static const char *inv[] = { "x1=(y1+y2)/2", "x2=(y1-y2)/2" };
   return (AstMapping *) astMathMap( 2, 2, 2, fwd, 2, inv, " " );
}

static AstMapping *lutmap( void ) {
   double lut[ 4 ] = { 1.0, 2.0, 4.0, 8.0 };
   return (AstMapping *) astLutMap( 4, lut, 1.0, 1.0, " " );
}

/* A FrameSet with ID and Ident set or not on itself and its Mapping. */
static AstObject *names( int id, int ident ) {
   AstMapping *map = zoom( 1, 2.0 );
   AstObject *fs;
   if( id ) astSetC( map, "ID", "map-id" );
   if( ident ) astSetC( map, "Ident", "map-ident" );
   fs = plain( map );
   if( id ) astSetC( fs, "ID", "fs-id" );
   if( ident ) astSetC( fs, "Ident", "fs-ident" );
   return fs;
}

/* A sink that keeps nothing. */
static void discard( const char *line ) {
   (void) line;
}

/* Build the Object of the given name, or return NULL. */
/* The directory of cases.txt, ending in a slash, or empty, for a case
   that reads a file of the repository. */
static char case_dir[ 4096 ];

static AstObject *build( const char *n ) {
   double c[ 64 ];
   double lb[ 4 ], ub[ 4 ];
   double m[ 9 ];
   double s[ 4 ];
   int inperm[ 4 ], outperm[ 4 ];
   int i, j;
   char name[ 128 ];

#define IS( x ) ( !strcmp( n, x ) )

/* testyamlchan.c */
   if( IS( "tyc-fitswcs-handbuilt" ) ) return (AstObject *) fitswcs_handbuilt();
   if( IS( "tyc-divide-handbuilt" ) ) return (AstObject *) divide_handbuilt();
   if( IS( "tyc-sphmap" ) ) {
      return fs2( astFrame( 3, "Domain=CART3D" ), (AstMapping *) astSphMap( " " ),
                  astFrame( 2, "Domain=SPH" ) );
   }
   if( IS( "tyc-affine" ) ) {
      s[ 0 ] = 100.0;
      s[ 1 ] = -50.0;
      return plain( cmp( matrix2( 0.6, -0.8, 0.8, 0.6 ), shiftn( 2, s ), 1 ) );
   }
   if( IS( "tyc-cheby-1d" ) ) {
      double c1[] = { 1.0, 1, 1,   0.25, 1, 3 };
      lb[ 0 ] = 10.0;
      ub[ 0 ] = 0.0;
      return plain( (AstMapping *) astChebyMap( 1, 1, 2, c1, 0, NULL, lb, ub,
                                                NULL, NULL, " " ) );
   }
   if( IS( "tyc-cheby-2d-separable" ) ) {
      double c2[] = { 1.0, 1, 1, 0,   0.25, 1, 3, 0,   1.0, 2, 0, 1 };
      lb[ 0 ] = 10.0;
      lb[ 1 ] = -1.0;
      ub[ 0 ] = 0.0;
      ub[ 1 ] = 1.0;
      return plain( (AstMapping *) astChebyMap( 2, 2, 3, c2, 0, NULL, lb, ub,
                                                NULL, NULL, " " ) );
   }
   if( IS( "tyc-cheby-2d-cross" ) ) {
      double c3[] = { 1.0, 1, 1, 0,   0.1, 1, 1, 1,   7.0, 2, 0, 0 };
      lb[ 0 ] = -2.0;
      lb[ 1 ] = 3.0;
      ub[ 0 ] = 2.0;
      ub[ 1 ] = 5.0;
      return plain( (AstMapping *) astChebyMap( 2, 2, 3, c3, 0, NULL, lb, ub,
                                                NULL, NULL, " " ) );
   }
   if( IS( "tyc-poly-const" ) ) {
      double cp[] = { 7.0, 1, 0 };
      return plain( (AstMapping *) astPolyMap( 1, 1, 1, cp, 0, NULL, " " ) );
   }
   if( IS( "tyc-earthlocation" ) ) {
      return fs2( pixel( 2 ), (AstMapping *) astUnitMap( 2, " " ),
                  (AstFrame *) astSkyFrame( "System=AZEL,ObsLat=19.8,"
                                            "ObsLon=-155.5,ObsAlt=4200,"
                                            "Epoch=2020.5" ) );
   }
   if( IS( "tyc-specframe" ) ) return (AstObject *) astSpecFrame( " " );
   if( IS( "tyc-azp" ) || IS( "tyc-szp" ) ) {
      AstMapping *map;
      if( IS( "tyc-azp" ) ) {
         map = (AstMapping *) astWcsMap( 2, AST__AZP, 1, 2, "PV2_1=2.0,PV2_2=30.0" );
      } else {
         map = (AstMapping *) astWcsMap( 2, AST__SZP, 1, 2,
                                         "PV2_1=2.0,PV2_2=10.0,PV2_3=60.0" );
      }
      return plain( inverted( map ) );
   }

/* UnitMap */
   if( IS( "unitmap-1" ) ) return (AstObject *) astUnitMap( 1, " " );
   if( IS( "unitmap-2" ) ) return (AstObject *) astUnitMap( 2, " " );
   if( IS( "unitmap-3" ) ) return (AstObject *) astUnitMap( 3, " " );
   if( IS( "unitmap-2-inverted" ) ) return (AstObject *) inverted( (AstMapping *) astUnitMap( 2, " " ) );
   if( IS( "plain-unitmap-2" ) ) return plain( (AstMapping *) astUnitMap( 2, " " ) );
   if( IS( "pixsky-unitmap" ) ) return pixsky( (AstMapping *) astUnitMap( 2, " " ) );
   if( IS( "skysky-unitmap" ) ) return skysky( (AstMapping *) astUnitMap( 2, " " ) );
   if( IS( "skypix-unitmap" ) ) return skypix( (AstMapping *) astUnitMap( 2, " " ) );

/* ZoomMap */
   if( IS( "zoommap-1" ) ) return (AstObject *) zoom( 1, 2.5 );
   if( IS( "zoommap-3" ) ) return (AstObject *) zoom( 3, 2.5 );
   if( IS( "zoommap-1-inverted" ) ) return (AstObject *) inverted( zoom( 1, 4.0 ) );
   if( IS( "zoommap-3-inverted" ) ) return (AstObject *) inverted( zoom( 3, 4.0 ) );
   if( IS( "zoommap-1-dd2r" ) ) return (AstObject *) zoom( 1, AST__DD2R );
   if( IS( "zoommap-1-dr2d" ) ) return (AstObject *) zoom( 1, AST__DR2D );
   if( IS( "zoommap-1-dd2r-inverted" ) ) return (AstObject *) inverted( zoom( 1, AST__DD2R ) );
   if( IS( "zoommap-1-dr2d-inverted" ) ) return (AstObject *) inverted( zoom( 1, AST__DR2D ) );
   if( IS( "zoommap-2-dd2r" ) ) return (AstObject *) zoom( 2, AST__DD2R );
   if( IS( "zoommap-1-dd2r-id" ) ) {
      AstMapping *map = zoom( 1, AST__DD2R );
      astSetC( map, "ID", "degrees" );
      return (AstObject *) map;
   }
   if( IS( "plain-zoommap-2-dd2r" ) ) return plain( zoom( 2, AST__DD2R ) );
   if( IS( "plain-zoommap-1-inverted" ) ) return plain( inverted( zoom( 1, 4.0 ) ) );
   if( IS( "pixsky-zoommap-2" ) ) return pixsky( zoom( 2, 3.0 ) );
   if( IS( "skypix-zoommap-2" ) ) return skypix( zoom( 2, 3.0 ) );
   if( IS( "zoommap-0" ) ) return (AstObject *) zoom( 0, 2.0 );
   if( IS( "zoommap-6-dd2r" ) ) return (AstObject *) zoom( 6, AST__DD2R );
   if( IS( "zoommap-5-dr2d-inverted" ) ) return (AstObject *) inverted( zoom( 5, AST__DR2D ) );
   if( IS( "zoommap-4-inverted-id" ) ) {
      AstMapping *map = inverted( zoom( 4, 0.5 ) );
      astSetC( map, "ID", "halve" );
      return (AstObject *) map;
   }

/* Steps that reach the less common paths of the writer's simplification:
   conversions from radians to degrees and back that cancel, leaving
   nothing; a concatenate holding a compose that simplifies; and
   conversions next to a concatenate that can absorb them. */
   if( IS( "plain-zoommap-dr2d-dd2r" ) ) {
      return plain( cmp( zoom( 2, AST__DR2D ), zoom( 2, AST__DD2R ), 1 ) );
   }
   if( IS( "plain-concatenate-of-compose-with-unitmap" ) ) {
      return plain( cmp( cmp( zoom( 1, 2.0 ),
                              (AstMapping *) astUnitMap( 1, " " ), 1 ),
                         shift1( 3.0 ), 0 ) );
   }
   if( IS( "pixsky-parallel-zoommaps" ) ) {
      return pixsky( cmp( zoom( 1, 0.5 ), zoom( 1, 2.0 ), 0 ) );
   }
   if( IS( "skypix-parallel-shiftmaps" ) ) {
      return skypix( cmp( shift1( 1.0 ), shift1( 2.0 ), 0 ) );
   }
   if( IS( "plain-permmap-cycle-3" ) ) {
      return plain( (AstMapping *) build( "permmap-cycle-3" ) );
   }
   if( IS( "plain-permmap-constants" ) ) {
      return plain( (AstMapping *) build( "permmap-constants" ) );
   }

/* ShiftMap */
   s[ 0 ] = 1.5;
   s[ 1 ] = -2.25;
   s[ 2 ] = 10.0;
   if( IS( "shiftmap-1" ) ) return (AstObject *) shiftn( 1, s );
   if( IS( "shiftmap-3" ) ) return (AstObject *) shiftn( 3, s );
   if( IS( "shiftmap-1-inverted" ) ) return (AstObject *) inverted( shiftn( 1, s ) );
   if( IS( "shiftmap-3-inverted" ) ) return (AstObject *) inverted( shiftn( 3, s ) );
   if( IS( "plain-shiftmap-3" ) ) return plain( shiftn( 3, s ) );
   if( IS( "pixsky-shiftmap-2" ) ) return pixsky( shiftn( 2, s ) );
   if( IS( "shiftmap-0" ) ) return (AstObject *) shiftn( 0, s );
   if( IS( "shiftmap-8" ) || IS( "shiftmap-8-inverted-id" ) ) {
      double s8[ 8 ] = { 1.5, -2.25, 10.0, 0.0, -7.5, 3.125, 1.0e6, -0.5 };
      AstMapping *map = shiftn( 8, s8 );
      if( IS( "shiftmap-8" ) ) return (AstObject *) map;
      map = inverted( map );
      astSetC( map, "ID", "offsets" );
      return (AstObject *) map;
   }

/* WinMap */
   if( IS( "winmap-1" ) ) return (AstObject *) winmap( 1 );
   if( IS( "winmap-2" ) ) return (AstObject *) winmap( 2 );
   if( IS( "winmap-3" ) ) return (AstObject *) winmap( 3 );
   if( IS( "winmap-4" ) ) return (AstObject *) winmap( 4 );
   if( IS( "winmap-1-inverted" ) ) return (AstObject *) inverted( winmap( 1 ) );
   if( IS( "winmap-2-inverted" ) ) return (AstObject *) inverted( winmap( 2 ) );
   if( IS( "plain-winmap-3" ) ) return plain( winmap( 3 ) );
   if( IS( "pixsky-winmap-2" ) ) return pixsky( winmap( 2 ) );
   if( IS( "skypix-winmap-2" ) ) return skypix( winmap( 2 ) );
   if( IS( "winmap-0" ) ) return (AstObject *) winmap( 0 );
   if( IS( "winmap-1-zero-scale" ) ) {
      double ina[ 1 ] = { 0.0 }, inb[ 1 ] = { 1.0 };
      double outa[ 1 ] = { 5.0 }, outb[ 1 ] = { 5.0 };
      return (AstObject *) astWinMap( 1, ina, inb, outa, outb, " " );
   }
   if( IS( "winmap-7" ) ) return (AstObject *) winmap( 7 );
   if( IS( "winmap-8" ) ) return (AstObject *) winmap( 8 );
   if( IS( "winmap-7-inverted-id" ) ) {
      AstMapping *map = inverted( winmap( 7 ) );
      astSetC( map, "ID", "window" );
      return (AstObject *) map;
   }

/* MatrixMap */
   if( IS( "matrixmap-2x2-full" ) ) return (AstObject *) matrix2( 0.6, -0.8, 0.8, 0.6 );
   if( IS( "matrixmap-2x2-diagonal" ) ) {
      m[ 0 ] = 2.0;
      m[ 1 ] = 0.5;
      return (AstObject *) astMatrixMap( 2, 2, 1, m, " " );
   }
   if( IS( "matrixmap-2x2-unit" ) ) return (AstObject *) astMatrixMap( 2, 2, 2, NULL, " " );
   if( IS( "matrixmap-3x3" ) ) {
      sky_rotation( 10.0, 20.0, m );
      return (AstObject *) astMatrixMap( 3, 3, 0, m, " " );
   }
   if( IS( "matrixmap-2in-3out" ) ) {
      for( i = 0; i < 6; i++ ) m[ i ] = i + 1.0;
      return (AstObject *) astMatrixMap( 2, 3, 0, m, " " );
   }
   if( IS( "matrixmap-2x2-full-inverted" ) ) return (AstObject *) inverted( matrix2( 1.0, 2.0, 3.0, 4.0 ) );
   if( IS( "matrixmap-2x2-diagonal-inverted" ) ) {
      m[ 0 ] = 2.0;
      m[ 1 ] = 0.5;
      return (AstObject *) inverted( (AstMapping *) astMatrixMap( 2, 2, 1, m, " " ) );
   }
   if( IS( "pixsky-matrixmap-2x2" ) ) return pixsky( matrix2( 0.6, -0.8, 0.8, 0.6 ) );
   if( IS( "skypix-matrixmap-2x2" ) ) return skypix( matrix2( 0.6, -0.8, 0.8, 0.6 ) );
   if( IS( "matrixmap-2x2-singular-inverted" ) ) {
      return (AstObject *) inverted( matrix2( 1.0, 2.0, 2.0, 4.0 ) );
   }
   if( IS( "plain-matrixmap-2x2-singular-inverted" ) ) {
      return plain( inverted( matrix2( 1.0, 2.0, 2.0, 4.0 ) ) );
   }

/* PermMap */
   if( IS( "permmap-swap" ) || IS( "permmap-swap-inverted" ) ) {
      outperm[ 0 ] = 2;
      outperm[ 1 ] = 1;
      AstMapping *map = (AstMapping *) astPermMap( 2, outperm, 2, outperm, NULL, " " );
      return (AstObject *) ( IS( "permmap-swap" ) ? map : inverted( map ) );
   }
   if( IS( "permmap-cycle-3" ) ) {
      outperm[ 0 ] = 2;
      outperm[ 1 ] = 3;
      outperm[ 2 ] = 1;
      inperm[ 0 ] = 3;
      inperm[ 1 ] = 1;
      inperm[ 2 ] = 2;
      return (AstObject *) astPermMap( 3, inperm, 3, outperm, NULL, " " );
   }
   if( IS( "permmap-duplicate" ) ) {
      outperm[ 0 ] = 1;
      outperm[ 1 ] = 2;
      outperm[ 2 ] = 1;
      inperm[ 0 ] = 1;
      inperm[ 1 ] = 2;
      return (AstObject *) astPermMap( 2, inperm, 3, outperm, NULL, " " );
   }
   if( IS( "permmap-one-constant" ) || IS( "permmap-one-constant-inverted" ) ||
       IS( "plain-permmap-one-constant" ) ) {
      AstMapping *map;
      c[ 0 ] = 7.5;
      outperm[ 0 ] = 2;
      outperm[ 1 ] = -1;
      outperm[ 2 ] = 1;
      inperm[ 0 ] = 3;
      inperm[ 1 ] = 1;
      map = (AstMapping *) astPermMap( 2, inperm, 3, outperm, c, " " );
      if( IS( "permmap-one-constant" ) ) return (AstObject *) map;
      if( IS( "permmap-one-constant-inverted" ) ) return (AstObject *) inverted( map );
      return plain( map );
   }
   if( IS( "permmap-constants" ) ) {
      c[ 0 ] = 7.5;
      c[ 1 ] = -1.25;
      outperm[ 0 ] = -2;
      outperm[ 1 ] = 1;
      outperm[ 2 ] = -1;
      outperm[ 3 ] = 2;
      inperm[ 0 ] = 2;
      inperm[ 1 ] = 4;
      return (AstObject *) astPermMap( 2, inperm, 4, outperm, c, " " );
   }
   if( IS( "permmap-single-constant" ) ) {
      c[ 0 ] = 3.25;
      outperm[ 0 ] = -1;
      return (AstObject *) astPermMap( 2, NULL, 1, outperm, c, " " );
   }
   if( IS( "permmap-all-constant" ) ) {
      c[ 0 ] = 3.25;
      c[ 1 ] = 4.5;
      outperm[ 0 ] = -1;
      outperm[ 1 ] = -2;
      return (AstObject *) astPermMap( 2, NULL, 2, outperm, c, " " );
   }
   if( IS( "permmap-bad-output" ) ) {
      return (AstObject *) astPermMap( 1, NULL, 2, NULL, NULL, " " );
   }
   if( IS( "permmap-drop" ) ) {
      c[ 0 ] = 9.0;
      outperm[ 0 ] = 1;
      outperm[ 1 ] = 3;
      inperm[ 0 ] = 1;
      inperm[ 1 ] = -1;
      inperm[ 2 ] = 2;
      return (AstObject *) astPermMap( 3, inperm, 2, outperm, c, " " );
   }
   if( IS( "permmap-one-output" ) ) {
      outperm[ 0 ] = 2;
      inperm[ 0 ] = 0;
      inperm[ 1 ] = 1;
      return (AstObject *) astPermMap( 2, inperm, 1, outperm, NULL, " " );
   }
   if( IS( "permmap-no-inputs" ) ) {
      c[ 0 ] = 3.25;
      c[ 1 ] = 4.5;
      outperm[ 0 ] = -1;
      outperm[ 1 ] = -2;
      return (AstObject *) astPermMap( 0, NULL, 2, outperm, c, " " );
   }
   if( IS( "plain-permmap-more-outputs" ) ) {
      c[ 0 ] = 7.5;
      c[ 1 ] = -1.25;
      outperm[ 0 ] = -1;
      outperm[ 1 ] = 1;
      outperm[ 2 ] = -2;
      inperm[ 0 ] = 2;
      return plain( (AstMapping *) astPermMap( 1, inperm, 3, outperm, c, " " ) );
   }

/* PolyMap */
   if( IS( "polymap-1d" ) ) {
      double cf[] = { 1.0, 1, 0,   2.0, 1, 1,   0.5, 1, 2 };
      return (AstObject *) astPolyMap( 1, 1, 3, cf, 0, NULL, " " );
   }
   if( IS( "polymap-1d-inverse" ) || IS( "polymap-1d-inverted" ) ) {
      double cf[] = { 1.0, 1, 0,   2.0, 1, 1 };
      double ci[] = { -0.5, 1, 0,   0.5, 1, 1 };
      AstMapping *map = (AstMapping *) astPolyMap( 1, 1, 2, cf, 2, ci, " " );
      return (AstObject *) ( IS( "polymap-1d-inverse" ) ? map : inverted( map ) );
   }
   if( IS( "polymap-2in-1out" ) ) {
      double cf[] = { 1.0, 1, 0, 0,   2.0, 1, 1, 0,   3.0, 1, 0, 2,   0.25, 1, 2, 1 };
      return (AstObject *) astPolyMap( 2, 1, 4, cf, 0, NULL, " " );
   }
   if( IS( "polymap-2in-2out" ) || IS( "plain-polymap-2in-2out" ) ) {
      double cf[] = { 1.0, 1, 1, 0,   0.5, 1, 0, 1,   -2.0, 2, 0, 0,   1.5, 2, 1, 1 };
      AstMapping *map = (AstMapping *) astPolyMap( 2, 2, 4, cf, 0, NULL, " " );
      return IS( "polymap-2in-2out" ) ? (AstObject *) map : plain( map );
   }
   if( IS( "polymap-2in-2out-inverse" ) ) {
      double cf[] = { 2.0, 1, 1, 0,   3.0, 2, 0, 1 };
      double ci[] = { 0.5, 1, 1, 0,   0.25, 2, 0, 1 };
      return (AstObject *) astPolyMap( 2, 2, 2, cf, 2, ci, " " );
   }
   if( IS( "polymap-1in-2out" ) ) {
      double cf[] = { 1.0, 1, 1,   2.0, 2, 2 };
      return (AstObject *) astPolyMap( 1, 2, 2, cf, 0, NULL, " " );
   }
   if( IS( "polymap-2out-empty-output" ) ) {
      double cf[] = { 1.0, 1, 1, 0,   0.5, 1, 0, 1 };
      return (AstObject *) astPolyMap( 2, 2, 2, cf, 0, NULL, " " );
   }
   if( IS( "polymap-constant-2in" ) ) {
      double cf[] = { 5.0, 1, 0, 0 };
      return (AstObject *) astPolyMap( 2, 1, 1, cf, 0, NULL, " " );
   }
   if( IS( "polymap-3in-1out" ) ) {
      double cf[] = { 1.0, 1, 1, 0, 0,   1.0, 1, 0, 1, 1 };
      return (AstObject *) astPolyMap( 3, 1, 2, cf, 0, NULL, " " );
   }
   if( IS( "polymap-1in-3out" ) ) {
      double cf[] = { 1.0, 1, 1,   1.0, 2, 2,   1.0, 3, 0 };
      return (AstObject *) astPolyMap( 1, 3, 3, cf, 0, NULL, " " );
   }
   if( IS( "polymap-iterinverse" ) ) {
      double cf[] = { 1.0, 1, 1,   0.1, 1, 3 };
      return (AstObject *) astPolyMap( 1, 1, 2, cf, 0, NULL, "IterInverse=1" );
   }
   if( IS( "polymap-inverse-only" ) ) {
      double ci[] = { 1.0, 1, 1,   0.1, 1, 3 };
      return (AstObject *) astPolyMap( 1, 1, 0, NULL, 2, ci, " " );
   }

/* ChebyMap */
   if( IS( "chebymap-1d" ) || IS( "chebymap-1d-inverted" ) ) {
      double cf[] = { 1.0, 1, 0,   2.0, 1, 1,   0.5, 1, 2 };
      lb[ 0 ] = -1.0;
      ub[ 0 ] = 3.0;
      AstMapping *map = (AstMapping *) astChebyMap( 1, 1, 3, cf, 0, NULL, lb, ub,
                                                    NULL, NULL, " " );
      return (AstObject *) ( IS( "chebymap-1d" ) ? map : inverted( map ) );
   }
   if( IS( "chebymap-2d" ) ) {
      double cf[] = { 1.0, 1, 1, 0,   0.5, 1, 0, 2,   -2.0, 2, 0, 0,   1.5, 2, 1, 1 };
      lb[ 0 ] = 0.0;
      lb[ 1 ] = -5.0;
      ub[ 0 ] = 10.0;
      ub[ 1 ] = 5.0;
      return (AstObject *) astChebyMap( 2, 2, 4, cf, 0, NULL, lb, ub, NULL,
                                        NULL, " " );
   }
   if( IS( "chebymap-1d-inverse" ) ) {
      double cf[] = { 1.0, 1, 0,   2.0, 1, 1 };
      double ci[] = { -0.5, 1, 0,   0.5, 1, 1 };
      double lbi[ 1 ] = { -1.0 }, ubi[ 1 ] = { 7.0 };
      lb[ 0 ] = 0.0;
      ub[ 0 ] = 3.0;
      return (AstObject *) astChebyMap( 1, 1, 2, cf, 2, ci, lb, ub, lbi, ubi, " " );
   }
   if( IS( "chebymap-2in-1out" ) ) {
      double cf[] = { 1.0, 1, 1, 1,   0.5, 1, 0, 0 };
      lb[ 0 ] = 0.0;
      lb[ 1 ] = 0.0;
      ub[ 0 ] = 1.0;
      ub[ 1 ] = 2.0;
      return (AstObject *) astChebyMap( 2, 1, 2, cf, 0, NULL, lb, ub, NULL,
                                        NULL, " " );
   }
   if( IS( "chebymap-3in-1out" ) ) {
      double cf[] = { 1.0, 1, 1, 0, 0 };
      lb[ 0 ] = lb[ 1 ] = lb[ 2 ] = 0.0;
      ub[ 0 ] = ub[ 1 ] = ub[ 2 ] = 1.0;
      return (AstObject *) astChebyMap( 3, 1, 1, cf, 0, NULL, lb, ub, NULL,
                                        NULL, " " );
   }

/* WcsMap */
   for( i = 0; i < NPROJ; i++ ) {
      snprintf( name, sizeof name, "wcsmap-%s", projections[ i ].name );
      if( IS( name ) ) return (AstObject *) pix2sky( i );
      snprintf( name, sizeof name, "pixsky-wcsmap-%s", projections[ i ].name );
      if( IS( name ) ) return pixsky( pix2sky( i ) );
   }
   if( IS( "wcsmap-tan-sky2pix" ) ) return (AstObject *) astWcsMap( 2, AST__TAN, 1, 2, " " );
   if( IS( "skypix-wcsmap-tan" ) ) return skypix( (AstMapping *) astWcsMap( 2, AST__TAN, 1, 2, " " ) );
   if( IS( "wcsmap-azp-default" ) ) return (AstObject *) inverted( (AstMapping *) astWcsMap( 2, AST__AZP, 1, 2, " " ) );
   if( IS( "wcsmap-sin-default" ) ) return (AstObject *) inverted( (AstMapping *) astWcsMap( 2, AST__SIN, 1, 2, " " ) );
   if( IS( "wcsmap-tan-3axis" ) ) return (AstObject *) inverted( (AstMapping *) astWcsMap( 3, AST__TAN, 1, 2, " " ) );
   if( IS( "wcsmap-tan-3axis-lon3-lat1" ) ) return (AstObject *) inverted( (AstMapping *) astWcsMap( 3, AST__TAN, 3, 1, " " ) );
   if( IS( "wcsmap-azp-3axis" ) ) return (AstObject *) inverted( (AstMapping *) astWcsMap( 3, AST__AZP, 2, 3, "PV3_1=2.0,PV3_2=30.0" ) );
   if( IS( "wcsmap-tan-swapped" ) ) return (AstObject *) inverted( (AstMapping *) astWcsMap( 2, AST__TAN, 2, 1, " " ) );
   if( IS( "plain-wcsmap-tan" ) ) return plain( inverted( (AstMapping *) astWcsMap( 2, AST__TAN, 1, 2, " " ) ) );
   if( IS( "plain-wcsmap-tan-3axis" ) ) return plain( inverted( (AstMapping *) astWcsMap( 3, AST__TAN, 1, 2, " " ) ) );
   if( IS( "pixsky-wcsmap-tan-swapped" ) ) return pixsky( inverted( (AstMapping *) astWcsMap( 2, AST__TAN, 2, 1, " " ) ) );
   if( IS( "plain-wcsmap-tan-3axis-lon2-lat3" ) ) return plain( inverted( (AstMapping *) astWcsMap( 3, AST__TAN, 2, 3, " " ) ) );
   if( IS( "plain-wcsmap-tan-3axis-lon3-lat1" ) ) return plain( inverted( (AstMapping *) astWcsMap( 3, AST__TAN, 3, 1, " " ) ) );
   for( i = 0; i < NPROJ; i++ ) if( !strcmp( projections[ i ].name, "zpn" ) ) break;
   if( IS( "plain-wcsmap-zpn" ) ) return plain( pix2sky( i ) );
   if( IS( "skysky-wcsmap-zpn" ) ) return skysky( pix2sky( i ) );

/* SphMap */
   if( IS( "sphmap" ) ) return (AstObject *) astSphMap( " " );
   if( IS( "sphmap-inverted" ) ) return (AstObject *) astSphMap( "Invert=1" );
   if( IS( "skycart-sphmap" ) ) return fs2( icrs(), (AstMapping *) astSphMap( "Invert=1" ),
                                            astFrame( 3, "Domain=CART3D" ) );
   if( IS( "plain-sphmap-inverted" ) ) return plain( (AstMapping *) astSphMap( "Invert=1" ) );

/* rotate3d */
   if( IS( "rotate3d" ) ) return (AstObject *) rotation( 1.0 );
   if( IS( "skysky-rotate3d" ) ) return skysky( rotation( 1.0 ) );
   if( IS( "rotate3d-unit-matrix" ) ) {
      return (AstObject *) cmp( cmp( (AstMapping *) astSphMap( "Invert=1" ),
                                     (AstMapping *) astMatrixMap( 3, 3, 2, NULL, " " ), 1 ),
                                (AstMapping *) astSphMap( " " ), 1 );
   }
   if( IS( "rotate3d-parallel" ) ) {
      double rot[ 9 ];
      sky_rotation( 270.0, 64.6023730065, rot );
      return (AstObject *) cmp( cmp( (AstMapping *) astSphMap( "Invert=1" ),
                                     (AstMapping *) astMatrixMap( 3, 3, 0, rot, " " ), 0 ),
                                (AstMapping *) astSphMap( " " ), 0 );
   }
   if( IS( "rotate3d-inverted" ) ) return (AstObject *) inverted( rotation( 1.0 ) );
   if( IS( "rotate3d-parallel-sphmaps-reversed" ) ) {
      double rot[ 9 ];
      sky_rotation( 270.0, 64.6023730065, rot );
      return (AstObject *) cmp( cmp( (AstMapping *) astSphMap( " " ),
                                     (AstMapping *) astMatrixMap( 3, 3, 0, rot, " " ), 0 ),
                                (AstMapping *) astSphMap( "Invert=1" ), 0 );
   }
/* SimplifyAsdf */
   if( IS( "simplify-named-compose-one-left" ) ) {
      AstMapping *map = cmp( (AstMapping *) astUnitMap( 1, " " ), zoom( 1, 3.0 ), 1 );
      astSetC( map, "ID", "named" );
      return plain( map );
   }
   if( IS( "simplify-named-inner-compose" ) ) {
      AstMapping *inner, *shift;
      s[ 0 ] = 0.1;
      s[ 1 ] = 0.2;
      shift = shiftn( 2, s );
      astSetC( shift, "ID", "s" );
      inner = cmp( zoom( 2, 3.0 ), shift, 1 );
      astSetC( inner, "ID", "inner" );
      return skypix( cmp( inner, zoom( 2, 2.0 ), 1 ) );
   }
   if( IS( "simplify-tranmap-zooms" ) ) {
      AstMapping *a = zoom( 2, 3.0 ), *b = zoom( 2, 0.5 );
      AstMapping *map = (AstMapping *) astTranMap( a, b, " " );
      astAnnul( a );
      astAnnul( b );
      return skypix( map );
   }
   if( IS( "simplify-parallel-tranmap-zoom" ) ) {
      AstMapping *a = zoom( 1, 3.0 ), *b = zoom( 1, 0.5 );
      AstMapping *map = (AstMapping *) astTranMap( a, b, " " );
      astAnnul( a );
      astAnnul( b );
      return skypix( cmp( map, zoom( 1, 4.0 ), 0 ) );
   }
   if( IS( "simplify-tranmap-affine" ) ) {
      AstMapping *a, *b, *map;
      s[ 0 ] = 1.0;
      s[ 1 ] = -2.0;
      a = cmp( matrix2( 0.6, -0.8, 0.8, 0.6 ), shiftn( 2, s ), 1 );
      b = cmp( matrix2( 2.0, 0.0, 0.0, 2.0 ), shiftn( 2, s ), 1 );
      map = (AstMapping *) astTranMap( a, b, " " );
      astAnnul( a );
      astAnnul( b );
      return skypix( map );
   }
   if( IS( "rotate3d-not-rotation" ) ) return (AstObject *) rotation( 2.0 );
   if( IS( "skysky-rotate3d-not-rotation" ) ) return skysky( rotation( 2.0 ) );
   if( IS( "rotate3d-in-chain" ) ) {
      s[ 0 ] = 0.1;
      s[ 1 ] = 0.2;
      return (AstObject *) cmp( cmp( zoom( 2, 0.5 ), rotation( 1.0 ), 1 ),
                                shiftn( 2, s ), 1 );
   }
   if( IS( "skyconvert-fk5-galactic" ) ) {
      AstSkyFrame *a = astSkyFrame( "System=FK5" );
      AstSkyFrame *b = astSkyFrame( "System=GALACTIC" );
      AstObject *fs = (AstObject *) astConvert( a, b, "" );
      astAnnul( a );
      astAnnul( b );
      return fs;
   }

/* TranMap */
   if( IS( "tranmap" ) || IS( "tranmap-inverted" ) || IS( "tranmap-id" ) ||
       IS( "plain-tranmap" ) ) {
      AstMapping *fwd = zoom( 1, 2.0 );
      AstMapping *inv = shift1( 3.0 );
      AstMapping *map = (AstMapping *) astTranMap( fwd, inv, " " );
      astAnnul( fwd );
      astAnnul( inv );
      if( IS( "tranmap-inverted" ) ) astInvert( map );
      if( IS( "tranmap-id" ) ) astSetC( map, "ID", "tran" );
      if( IS( "plain-tranmap" ) ) return plain( map );
      return (AstObject *) map;
   }
   if( IS( "tranmap-unwritable-forward" ) || IS( "tranmap-unwritable-inverse" ) ) {
      AstMapping *a = mathmap2();
      AstMapping *b = matrix2( 1.0, 0.0, 0.0, 2.0 );
      AstMapping *map;
      if( IS( "tranmap-unwritable-forward" ) ) {
         map = (AstMapping *) astTranMap( a, b, " " );
      } else {
         map = (AstMapping *) astTranMap( b, a, " " );
      }
      astAnnul( a );
      astAnnul( b );
      return (AstObject *) map;
   }
   if( IS( "tranmap-nested" ) ) {
      AstMapping *inner_fwd = zoom( 1, 2.0 );
      AstMapping *inner_inv = shift1( 3.0 );
      AstMapping *inner = (AstMapping *) astTranMap( inner_fwd, inner_inv, " " );
      AstMapping *outer_inv = zoom( 1, 5.0 );
      AstMapping *map = (AstMapping *) astTranMap( inner, outer_inv, " " );
      astAnnul( inner_fwd );
      astAnnul( inner_inv );
      astAnnul( inner );
      astAnnul( outer_inv );
      return (AstObject *) map;
   }
   if( IS( "tranmap-permmap" ) ) {
      AstMapping *fwd, *inv, *map;
      outperm[ 0 ] = 2;
      outperm[ 1 ] = 1;
      fwd = (AstMapping *) astPermMap( 2, outperm, 2, outperm, NULL, " " );
      inv = (AstMapping *) astUnitMap( 2, " " );
      map = (AstMapping *) astTranMap( fwd, inv, " " );
      astAnnul( fwd );
      astAnnul( inv );
      return (AstObject *) map;
   }

/* CmpMap */
   if( IS( "cmpmap-series" ) ) return (AstObject *) cmp( shift1( 1.0 ), zoom( 1, 2.0 ), 1 );
   if( IS( "plain-cmpmap-series" ) ) return plain( cmp( shift1( 1.0 ), zoom( 1, 2.0 ), 1 ) );
   if( IS( "cmpmap-parallel" ) ) return (AstObject *) cmp( shift1( 1.0 ), zoom( 1, 2.0 ), 0 );
   if( IS( "cmpmap-nested-left" ) ) {
      return (AstObject *) cmp( cmp( shift1( 1.0 ), zoom( 1, 2.0 ), 1 ), shift1( 3.0 ), 1 );
   }
   if( IS( "cmpmap-nested-right" ) ) {
      return (AstObject *) cmp( shift1( 1.0 ), cmp( zoom( 1, 2.0 ), shift1( 3.0 ), 1 ), 1 );
   }
   if( IS( "cmpmap-parallel-in-series" ) ) {
      s[ 0 ] = 1.0;
      s[ 1 ] = 2.0;
      return (AstObject *) cmp( cmp( shift1( 1.0 ), zoom( 1, 2.0 ), 0 ), shiftn( 2, s ), 1 );
   }
   if( IS( "cmpmap-series-in-parallel" ) ) {
      return (AstObject *) cmp( cmp( shift1( 1.0 ), zoom( 1, 2.0 ), 1 ), shift1( 5.0 ), 0 );
   }
   if( IS( "cmpmap-component-inverted" ) ) {
      return (AstObject *) cmp( inverted( shift1( 1.0 ) ), inverted( zoom( 1, 2.0 ) ), 1 );
   }
   if( IS( "cmpmap-inverted" ) ) return (AstObject *) inverted( cmp( shift1( 1.0 ), zoom( 1, 2.0 ), 1 ) );
   if( IS( "cmpmap-id" ) ) {
      AstMapping *map = cmp( shift1( 1.0 ), zoom( 1, 2.0 ), 1 );
      astSetC( map, "ID", "chain" );
      return (AstObject *) map;
   }
   if( IS( "cmpmap-unwritable" ) ) return (AstObject *) cmp( zoom( 2, 2.0 ), mathmap2(), 1 );
   if( IS( "cmpmap-with-unitmap" ) || IS( "plain-cmpmap-with-unitmap" ) ) {
      AstMapping *map = cmp( cmp( zoom( 1, 2.0 ), (AstMapping *) astUnitMap( 1, " " ), 1 ),
                             shift1( 3.0 ), 1 );
      return IS( "cmpmap-with-unitmap" ) ? (AstObject *) map : plain( map );
   }
   if( IS( "cmpmap-only-unitmaps" ) || IS( "plain-cmpmap-only-unitmaps" ) ||
       IS( "pixsky-cmpmap-only-unitmaps" ) ) {
      AstMapping *map = cmp( (AstMapping *) astUnitMap( 2, " " ),
                             (AstMapping *) astUnitMap( 2, " " ), 1 );
      if( IS( "cmpmap-only-unitmaps" ) ) return (AstObject *) map;
      if( IS( "plain-cmpmap-only-unitmaps" ) ) return plain( map );
      return pixsky( map );
   }

/* affine */
   s[ 0 ] = 100.0;
   s[ 1 ] = -50.0;
   if( IS( "affine-bare" ) ) {
      return (AstObject *) cmp( matrix2( 0.6, -0.8, 0.8, 0.6 ), shiftn( 2, s ), 1 );
   }
   if( IS( "affine-inverted-matrix" ) ) {
      return (AstObject *) cmp( inverted( matrix2( 1.0, 2.0, 3.0, 4.0 ) ), shiftn( 2, s ), 1 );
   }
   if( IS( "affine-in-chain" ) || IS( "plain-affine-in-chain" ) ) {
      AstMapping *map = cmp( cmp( cmp( zoom( 2, 2.0 ), matrix2( 0.6, -0.8, 0.8, 0.6 ), 1 ),
                                  shiftn( 2, s ), 1 ),
                             winmap( 2 ), 1 );
      return IS( "affine-in-chain" ) ? (AstObject *) map : plain( map );
   }
   if( IS( "affine-shift-first" ) ) {
      return (AstObject *) cmp( shiftn( 2, s ), matrix2( 0.6, -0.8, 0.8, 0.6 ), 1 );
   }
   if( IS( "affine-3d" ) ) {
      sky_rotation( 10.0, 20.0, m );
      s[ 2 ] = 7.0;
      return (AstObject *) cmp( (AstMapping *) astMatrixMap( 3, 3, 0, m, " " ),
                                shiftn( 3, s ), 1 );
   }
   if( IS( "affine-parallel" ) || IS( "plain-affine-parallel" ) ) {
      AstMapping *map = cmp( matrix2( 0.6, -0.8, 0.8, 0.6 ), shiftn( 2, s ), 0 );
      return IS( "affine-parallel" ) ? (AstObject *) map : plain( map );
   }
   if( IS( "affine-singular-inverted-matrix" ) ||
       IS( "plain-affine-singular-inverted-matrix" ) ) {
      AstMapping *map = cmp( inverted( matrix2( 1.0, 2.0, 2.0, 4.0 ) ), shiftn( 2, s ), 1 );
      return IS( "affine-singular-inverted-matrix" ) ? (AstObject *) map : plain( map );
   }
   if( IS( "affine-inverted-cmpmap" ) ) {
      return (AstObject *) inverted( cmp( matrix2( 0.6, -0.8, 0.8, 0.6 ), shiftn( 2, s ), 1 ) );
   }
   if( IS( "affine-two" ) ) {
      double s2[ 2 ] = { 1.0, 2.0 };
      return (AstObject *) cmp( cmp( cmp( matrix2( 0.6, -0.8, 0.8, 0.6 ), shiftn( 2, s ), 1 ),
                                     matrix2( 2.0, 0.0, 0.0, 3.0 ), 1 ),
                                shiftn( 2, s2 ), 1 );
   }
   if( IS( "affine-parallel-3-outputs" ) ) {
      double m6[ 6 ] = { 1.0, 2.0, 3.0, 4.0, 5.0, 6.0 };
      return (AstObject *) cmp( (AstMapping *) astMatrixMap( 2, 3, 0, m6, " " ),
                                shiftn( 2, s ), 0 );
   }
   if( IS( "affine-inverted-matrix-in-chain" ) ) {
      return (AstObject *) cmp( cmp( zoom( 2, 2.0 ),
                                     inverted( matrix2( 1.0, 2.0, 3.0, 4.0 ) ), 1 ),
                                shiftn( 2, s ), 1 );
   }
   if( IS( "affine-bare-id" ) ) {
      AstMapping *map = cmp( matrix2( 0.6, -0.8, 0.8, 0.6 ), shiftn( 2, s ), 1 );
      astSetC( map, "ID", "whole" );
      return (AstObject *) map;
   }
   if( IS( "affine-in-chain-id" ) ) {
      AstMapping *map = cmp( cmp( cmp( zoom( 2, 2.0 ), matrix2( 0.6, -0.8, 0.8, 0.6 ), 1 ),
                                  shiftn( 2, s ), 1 ),
                             winmap( 2 ), 1 );
      astSetC( map, "ID", "chain" );
      return (AstObject *) map;
   }
   if( IS( "affine-parallel-chain-named" ) ) {
      AstMapping *map = cmp( cmp( cmp( matrix2( 0.6, -0.8, 0.8, 0.6 ), shiftn( 2, s ), 0 ),
                                  zoom( 1, 2.0 ), 0 ),
                             shift1( 3.0 ), 0 );
      astSetC( map, "ID", "AST__DR2D" );
      return (AstObject *) map;
   }
   if( IS( "notasdf-affine-in-parallel" ) ) {
      double s2[ 2 ] = { 1.0, 2.0 };
      return (AstObject *) cmp( cmp( matrix2( 0.6, -0.8, 0.8, 0.6 ), shiftn( 2, s ), 1 ),
                                shiftn( 2, s2 ), 0 );
   }
/* An affine held, through a parallel CmpMap inverted when the series
   CmpMap holding it is made, in a series CmpMap that is no ASDF transform;
   with the parallel CmpMap's own Invert attribute kept, and changed back
   after the series CmpMap is made. */
   if( IS( "notasdf-component-affine" ) || IS( "notasdf-component-affine-reset" ) ) {
      AstMapping *g = affine_component();
      AstMapping *c = inverted( cmp( g, (AstMapping *) astUnitMap( 1, " " ), 0 ) );
      AstMapping *z = zoom( 3, 2.0 );
      AstMapping *p = (AstMapping *) astCmpMap( c, z, 1, " " );
      if( IS( "notasdf-component-affine-reset" ) ) astInvert( c );
      astAnnul( c );
      astAnnul( z );
      return (AstObject *) p;
   }
/* A rotation and an affine in a CmpMap with an Ident, which stops the
   CmpMap being expanded into the list searched for ASDF transforms, and a
   rotation whose own CmpMap has an Ident. */
   if( IS( "ident-rotate3d-outer" ) || IS( "ident-rotate3d-own" ) ) {
      AstMapping *rot = rotation( 1.0 );
      AstMapping *map;
      if( IS( "ident-rotate3d-own" ) ) astSetC( rot, "Ident", "rotation" );
      map = cmp( rot, zoom( 2, 2.0 ), 1 );
      if( IS( "ident-rotate3d-outer" ) ) astSetC( map, "Ident", "outer" );
      return plain( map );
   }
   if( IS( "ident-affine-outer" ) ) {
      AstMapping *map = cmp( cmp( matrix2( 0.6, -0.8, 0.8, 0.6 ), shiftn( 2, s ), 1 ),
                             zoom( 2, 2.0 ), 1 );
      astSetC( map, "Ident", "outer" );
      return plain( map );
   }
/* Steps whose transform has a custom inverse that differs from the inverse
   of a conversion between radians and degrees, or of an identity, that the
   transform is: from an ICRS SkyFrame, a TranMap of a ZoomMap of factor
   AST__DR2D; between plain Frames, a ShiftMap and a TranMap of a UnitMap;
   and from an ICRS SkyFrame, a parallel CmpMap named AST__DR2D of two
   TranMaps of a ZoomMap of factor AST__DR2D of one axis. */
   if( IS( "conversion-inverse-sky" ) ) {
      AstMapping *a = zoom( 2, AST__DR2D ), *b = zoom( 2, 0.5 );
      AstMapping *map = (AstMapping *) astTranMap( a, b, " " );
      astAnnul( a );
      astAnnul( b );
      return fs2( icrs(), map, world( 2 ) );
   }
   if( IS( "conversion-inverse-identity" ) ) {
      AstMapping *a = (AstMapping *) astUnitMap( 2, " " ), *b = zoom( 2, 0.5 );
      AstMapping *map = (AstMapping *) astTranMap( a, b, " " );
      astAnnul( a );
      astAnnul( b );
      s[ 0 ] = 0.1;
      s[ 1 ] = 0.2;
      return plain( cmp( shiftn( 2, s ), map, 1 ) );
   }
   if( IS( "conversion-inverse-named-concatenate" ) ) {
      AstMapping *a = zoom( 1, AST__DR2D ), *b = zoom( 1, 0.5 );
      AstMapping *map = (AstMapping *) astTranMap( a, b, " " );
      AstMapping *par = (AstMapping *) astCmpMap( map, map, 0, "ID=AST__DR2D" );
      astAnnul( a );
      astAnnul( b );
      astAnnul( map );
      return fs2( icrs(), par, world( 2 ) );
   }
/* From an ICRS SkyFrame, a TranMap of a ZoomMap whose inverse Mapping is a
   ZoomMap and a ShiftMap in series, into whose custom inverse no conversion
   can be merged. */
   if( IS( "simplify-tranmap-zoom-compose-inverse" ) ) {
      AstMapping *a, *b, *map;
      s[ 0 ] = 1.0;
      s[ 1 ] = -2.0;
      a = zoom( 2, 3.0 );
      b = cmp( zoom( 2, 0.5 ), shiftn( 2, s ), 1 );
      map = (AstMapping *) astTranMap( a, b, " " );
      astAnnul( a );
      astAnnul( b );
      return skypix( map );
   }
   if( IS( "notasdf-stops-at-tranmap" ) ) {
      double s2[ 2 ] = { 1.0, 2.0 };
      AstMapping *fwd = cmp( matrix2( 0.6, -0.8, 0.8, 0.6 ), shiftn( 2, s ), 1 );
      AstMapping *inv = (AstMapping *) astUnitMap( 2, " " );
      AstMapping *tran = (AstMapping *) astTranMap( fwd, inv, " " );
      astAnnul( fwd );
      astAnnul( inv );
      return (AstObject *) cmp( tran, shiftn( 2, s2 ), 0 );
   }
   if( IS( "pixsky-affine" ) ) {
      return pixsky( cmp( matrix2( 0.6, -0.8, 0.8, 0.6 ), shiftn( 2, s ), 1 ) );
   }

/* divide */
   if( IS( "divide-bare" ) ) return (AstObject *) divide( 3, "q=p/r", 0, 0 );
   if( IS( "divide-2d" ) ) return (AstObject *) divide( 2, "q=p/r", 0, 0 );
   if( IS( "plain-divide-2d" ) ) return plain( divide( 2, "q=p/r", 0, 0 ) );
   if( IS( "divide-1d" ) ) return (AstObject *) divide( 1, "q=p/r", 0, 0 );
   if( IS( "divide-wrong-expression" ) ) return (AstObject *) divide( 2, "q=p*r", 0, 0 );
   if( IS( "divide-a-inverted" ) ) return (AstObject *) divide( 3, "q=p/r", 1, 1 );
   if( !strncmp( n, "divide-unwritable-", 18 ) ||
       !strncmp( n, "plain-divide-unwritable-", 24 ) ||
       !strncmp( n, "divide-hidden-", 14 ) ||
       !strncmp( n, "plain-divide-hidden-", 20 ) ) {
      double s2[ 2 ] = { 3.0, 5.0 };
      const char *what = strrchr( n, '-' ) + 1;
      AstMapping *map;
      if( !strcmp( what, "a" ) && strstr( n, "unwritable" ) ) {
         map = divide_of( cmp( lutmap(), lutmap(), 0 ), shiftn( 2, s2 ), 0 );
      } else if( !strcmp( what, "b" ) && strstr( n, "unwritable" ) ) {
         map = divide_of( zoom( 2, 2.0 ), cmp( lutmap(), lutmap(), 0 ), 0 );
      } else if( !strcmp( what, "inverse" ) ) {
         AstMapping *inv = inverted( cmp( lutmap(), lutmap(), 0 ) );
         AstMapping *fwd = divide_of( zoom( 2, 2.0 ), shiftn( 2, s2 ), 0 );
         map = (AstMapping *) astTranMap( fwd, inv, " " );
         astAnnul( fwd );
         astAnnul( inv );
      } else {
         map = divide_of( zoom( 2, 2.0 ), shiftn( 2, s2 ),
                          !strcmp( what, "a" ) ? 1 : !strcmp( what, "b" ) ? 2 : 3 );
      }
      return !strncmp( n, "plain-", 6 ) ? plain( map ) : (AstObject *) map;
   }
   if( IS( "divide-inverted" ) ) return (AstObject *) divide_read_inverted();
   if( IS( "plain-divide-inverted" ) ) return plain( divide_read_inverted() );
   if( IS( "divide-wrong-fork" ) ) {
      int fork_perm[ 4 ] = { 2, 1, 1, 2 };
      int intrlv_perm[ 4 ] = { 1, 3, 2, 4 };
      return (AstObject *) divide_permuted( fork_perm, intrlv_perm );
   }
   if( IS( "divide-wrong-interleave" ) ) {
      int fork_perm[ 4 ] = { 1, 2, 1, 2 };
      int intrlv_perm[ 4 ] = { 1, 2, 3, 4 };
      return (AstObject *) divide_permuted( fork_perm, intrlv_perm );
   }
   if( IS( "divide-in-chain-unwritable-a" ) ) {
      double s2[ 2 ] = { 3.0, 5.0 };
      s[ 0 ] = 1.0;
      s[ 1 ] = 2.0;
      return (AstObject *) cmp( shiftn( 2, s ),
                                divide_of( cmp( lutmap(), lutmap(), 0 ),
                                           shiftn( 2, s2 ), 0 ), 1 );
   }
   if( IS( "divide-in-chain" ) ) {
      s[ 2 ] = 7.0;
      return (AstObject *) cmp( shiftn( 3, s ), divide( 3, "q=p/r", 0, 0 ), 1 );
   }

/* Frames */
   if( IS( "frame-1" ) ) return (AstObject *) astFrame( 1, "Domain=SPECTRUM" );
   if( IS( "frame-2" ) ) return (AstObject *) astFrame( 2, "Domain=PIXEL" );
   if( IS( "frame-3" ) ) return (AstObject *) astFrame( 3, "Domain=CUBE" );
   if( IS( "frame-2-nodomain" ) ) return (AstObject *) astFrame( 2, " " );
   if( IS( "frame-2-symbols" ) ) return (AstObject *) astFrame( 2, "Domain=PIXEL,Symbol(1)=x,Symbol(2)=y" );
   if( IS( "frame-2-units" ) ) return (AstObject *) astFrame( 2, "Domain=PIXEL,Unit(1)=pixel,Unit(2)=mm" );
   if( IS( "frame-2-labels" ) ) return (AstObject *) astFrame( 2, "Domain=PIXEL,Label(1)=custom:x,Label(2)=custom:y" );
   if( IS( "frame-3-all" ) ) {
      return (AstObject *) astFrame( 3, "Domain=CUBE,Symbol(1)=x,Symbol(2)=y,Symbol(3)=z,"
                                     "Unit(1)=pixel,Unit(2)=pixel,Unit(3)=Hz,"
                                     "Label(1)=pos.x,Label(2)=pos.y,Label(3)=em.freq" );
   }
   if( IS( "frame-11" ) ) return (AstObject *) every_axis( pixel( 11 ) );
   if( IS( "frame-15" ) ) return (AstObject *) every_axis( pixel( 15 ) );
   if( IS( "plain-frame-11" ) ) return plain_many_axes( 11 );
   if( IS( "plain-frame-15" ) ) return plain_many_axes( 15 );
   if( IS( "frame-3-partial" ) ) {
      return (AstObject *) astFrame( 3, "Domain=CUBE,Symbol(2)=y,Unit(3)=Hz,Label(1)=pos.x" );
   }
   if( IS( "skyframe-permuted" ) || IS( "pixsky-skyframe-permuted" ) ) {
      int perm[ 2 ] = { 2, 1 };
      AstFrame *sky = icrs();
      astPermAxes( sky, perm );
      if( IS( "skyframe-permuted" ) ) return (AstObject *) sky;
      return fs2( pixel( 2 ), inverted( (AstMapping *) astWcsMap( 2, AST__TAN, 1, 2, " " ) ), sky );
   }
   for( i = 0; i < NFULLSYS; i++ ) {
      for( j = 0; j < NSKYVAR; j++ ) {
         snprintf( name, sizeof name, "skyframe-%s-%s",
                   lower( full_systems[ i ] ), sky_variants[ j ].name );
         if( IS( name ) ) {
            AstObject *sky = (AstObject *) astSkyFrame( "System=%s", full_systems[ i ] );
            astSet( sky, "%s", sky_variants[ j ].attributes );
            return sky;
         }
      }
   }
   for( i = 0; i < NFULLSYS; i++ ) {
      snprintf( name, sizeof name, "fs1-skyframe-%s-all", lower( full_systems[ i ] ) );
      if( IS( name ) ) {
         AstFrame *sky = (AstFrame *) build( name + 4 );
         AstObject *fs = (AstObject *) astFrameSet( sky, " " );
         astAnnul( sky );
         return fs;
      }
   }
   for( i = 0; i < NOTHERSYS; i++ ) {
      snprintf( name, sizeof name, "skyframe-%s-plain", lower( other_systems[ i ] ) );
      if( IS( name ) ) return (AstObject *) astSkyFrame( "System=%s", other_systems[ i ] );
   }

/* What C does not write */
   if( IS( "specframe" ) ) return (AstObject *) astSpecFrame( "System=WAVE,Unit=Angstrom" );
   if( IS( "timeframe" ) ) return (AstObject *) astTimeFrame( "System=MJD" );
   if( IS( "cmpframe" ) ) return (AstObject *) cmpframe();
   if( IS( "box" ) ) return (AstObject *) box2();
   if( IS( "fluxframe" ) ) return (AstObject *) astFluxFrame( 1.0e9, NULL, " " );
   if( IS( "mathmap" ) ) return (AstObject *) mathmap2();
   if( IS( "lutmap" ) ) return (AstObject *) lutmap();
   if( IS( "plain-mathmap" ) ) return plain( mathmap2() );
   if( IS( "pixsky-mathmap" ) ) return pixsky( mathmap2() );
   if( IS( "skysky-mathmap" ) ) return skysky( mathmap2() );
   if( IS( "plain-lutmap" ) ) return plain( lutmap() );
   if( IS( "skysky-lutmap" ) ) return skysky( cmp( lutmap(), lutmap(), 0 ) );
   if( IS( "plain-specframe-middle" ) ) return middle( (AstFrame *) astSpecFrame( " " ), 0 );
   if( IS( "plain-timeframe-middle" ) ) return middle( (AstFrame *) astTimeFrame( " " ), 0 );
   if( IS( "skysky-specframe-middle" ) ) return middle( (AstFrame *) astSpecFrame( " " ), 1 );
   if( IS( "skysky-timeframe-middle" ) ) return middle( (AstFrame *) astTimeFrame( " " ), 1 );
   if( IS( "plain-cmpframe-middle" ) ) return middle( cmpframe(), 0 );
   if( IS( "skysky-cmpframe-middle" ) ) return middle( cmpframe(), 1 );
   if( IS( "plain-box-middle" ) ) return middle( box2(), 0 );
   if( IS( "skysky-box-middle" ) ) return middle( box2(), 1 );
   if( IS( "fs-specframe-only" ) ) {
      AstFrame *spec = (AstFrame *) astSpecFrame( " " );
      AstObject *fs = (AstObject *) astFrameSet( spec, " " );
      astAnnul( spec );
      return fs;
   }
   if( IS( "plain-specframe-last" ) ) {
      return fs2( pixel( 1 ), (AstMapping *) astUnitMap( 1, " " ),
                  (AstFrame *) astSpecFrame( " " ) );
   }

/* FrameSets */
   if( IS( "fs1-frame-3" ) ) {
      AstFrame *frame = pixel( 3 );
      AstObject *fs = (AstObject *) astFrameSet( frame, " " );
      astAnnul( frame );
      return fs;
   }
   if( IS( "fs1-frame-1-axis" ) ) {
      AstFrame *frame = astFrame( 1, "Domain=PIXEL,Symbol(1)=p,Unit(1)=m,Label(1)=Pee" );
      AstObject *fs = (AstObject *) astFrameSet( frame, " " );
      astAnnul( frame );
      return fs;
   }
   if( IS( "fs1-frame" ) || IS( "fs1-sky" ) ) {
      AstFrame *frame = IS( "fs1-frame" ) ? pixel( 2 ) : icrs();
      AstObject *fs = (AstObject *) astFrameSet( frame, " " );
      astAnnul( frame );
      return fs;
   }
   if( IS( "fs4" ) ) return (AstObject *) fs4();
   if( IS( "fs4-current-3" ) ) {
      AstFrameSet *fs = fs4();
      astSetI( fs, "Current", 3 );
      return (AstObject *) fs;
   }
   if( IS( "fs4-base-2" ) ) {
      AstFrameSet *fs = fs4();
      astSetI( fs, "Base", 2 );
      return (AstObject *) fs;
   }
   if( IS( "fs4-reversed" ) ) {
      AstFrameSet *fs = fs4();
      astSetI( fs, "Base", 4 );
      astSetI( fs, "Current", 1 );
      return (AstObject *) fs;
   }
   if( IS( "fs4-base-3-current-1" ) ) {
      AstFrameSet *fs = fs4();
      astSetI( fs, "Base", 3 );
      astSetI( fs, "Current", 1 );
      return (AstObject *) fs;
   }
   if( IS( "fs-tree" ) ) {
      AstFrameSet *fs = astFrameSet( pixel( 2 ), " " );
      s[ 0 ] = 1.0;
      s[ 1 ] = 2.0;
      astAddFrame( fs, 1, shiftn( 2, s ), astFrame( 2, "Domain=LEFT" ) );
      astAddFrame( fs, 1, zoom( 2, 3.0 ), astFrame( 2, "Domain=RIGHT" ) );
      astSetI( fs, "Base", 2 );
      astSetI( fs, "Current", 3 );
      return (AstObject *) fs;
   }

/* A SkyFrame that has no ASDF reference frame and no UCDs, in a FrameSet. */
   if( IS( "fs-helioecliptic-base" ) || IS( "fs-unknown-base" ) ||
       IS( "fs-helioecliptic-current" ) || IS( "fs-unknown-current" ) ) {
      AstFrame *sky = (AstFrame *) astSkyFrame( "System=%s",
                       strstr( n, "helio" ) ? "HELIOECLIPTIC" : "UNKNOWN" );
      if( strstr( n, "-base" ) ) return fs2( sky, zoom( 2, 2.0 ), pixel( 2 ) );
      return fs2( pixel( 2 ), zoom( 2, 2.0 ), sky );
   }

/* A FrameSet merged in at its current Frame, which is not its base Frame,
   so the link from its base Frame is stored the other way round; the path
   then goes down that link from the merged FrameSet's current Frame. */
   if( IS( "fs-merged-reversed-link" ) ) {
      AstFrameSet *fs, *other;
      s[ 0 ] = 1.0;
      s[ 1 ] = 2.0;
      other = astFrameSet( astFrame( 2, "Domain=B1" ), " " );
      astAddFrame( other, AST__BASE, zoom( 2, 3.0 ), astFrame( 2, "Domain=B2" ) );
      fs = astFrameSet( pixel( 2 ), " " );
      astAddFrame( fs, AST__BASE, shiftn( 2, s ), other );
      astAnnul( other );
      astSetI( fs, "Base", 1 );
      astSetI( fs, "Current", 2 );
      return (AstObject *) fs;
   }

/* A path up the tree through a Region, so the Mapping after the Region is
   joined, inverted, to the Region's. */
   if( IS( "fs-region-then-up" ) ) {
      AstFrameSet *fs;
      s[ 0 ] = 1.0;
      s[ 1 ] = 2.0;
      fs = astFrameSet( astFrame( 2, "Domain=TOP" ), " " );
      astAddFrame( fs, AST__BASE, zoom( 2, 3.0 ), box2() );
      astAddFrame( fs, AST__CURRENT, shiftn( 2, s ), astFrame( 2, "Domain=LEAF" ) );
      astSetI( fs, "Base", 3 );
      astSetI( fs, "Current", 1 );
      return (AstObject *) fs;
   }

/* A FrameSet whose current Frame has variants, the second of them, or the
   first, selected. */
   if( IS( "fs-variants" ) || IS( "fs-variants-other" ) ) {
      AstFrameSet *fs = (AstFrameSet *) plain( zoom( 2, 3.0 ) );
      astSetC( fs, "Domain", "A" );
      astAddVariant( fs, zoom( 2, 5.0 ), "B" );
      if( IS( "fs-variants-other" ) ) astSetC( fs, "Variant", "A" );
      return (AstObject *) fs;
   }

/* A compose with a custom inverse left with one transform once its identity
   is removed. */
   if( IS( "simplify-compose-one-left-inverse" ) ) {
      AstMapping *fwd = cmp( (AstMapping *) astUnitMap( 1, " " ), zoom( 1, 3.0 ), 1 );
      AstMapping *inv = zoom( 1, 0.25 );
      AstMapping *map = (AstMapping *) astTranMap( fwd, inv, " " );
      astAnnul( fwd );
      astAnnul( inv );
      return plain( map );
   }

/* A CmpMap of a UnitMap and a ZoomMap with an Ident, written with
   PreserveName as the name of the compose that simplifies to the ZoomMap's
   scale. */
   if( IS( "simplify-compose-one-left-ident" ) ) {
      AstMapping *map = cmp( (AstMapping *) astUnitMap( 1, " " ), zoom( 1, 3.0 ), 1 );
      astSetC( map, "Ident", "named" );
      return plain( map );
   }

/* A TranMap of two affine CmpMaps from a SkyFrame, the inverse used
   forward, so that the custom inverse is an affine too and both take a
   conversion between degrees and radians. */
   if( IS( "simplify-tranmap-affine-affine" ) ) {
      AstMapping *a, *b, *map;
      s[ 0 ] = 1.0;
      s[ 1 ] = -2.0;
      a = cmp( matrix2( 0.6, -0.8, 0.8, 0.6 ), shiftn( 2, s ), 1 );
      b = inverted( cmp( matrix2( 2.0, 0.0, 0.0, 2.0 ), shiftn( 2, s ), 1 ) );
      map = (AstMapping *) astTranMap( a, b, " " );
      astAnnul( a );
      astAnnul( b );
      return skypix( map );
   }

/* fs-tree with its base and current Frames swapped, so the path goes up
   the ZoomMap and down the ShiftMap, and a tree whose path goes up one
   link and down two. */
   if( IS( "fs-tree-reversed" ) || IS( "fs-tree-deep" ) ) {
      AstFrameSet *fs = astFrameSet( pixel( 2 ), " " );
      s[ 0 ] = 1.0;
      s[ 1 ] = 2.0;
      astAddFrame( fs, 1, shiftn( 2, s ), astFrame( 2, "Domain=LEFT" ) );
      astAddFrame( fs, 1, zoom( 2, 3.0 ), astFrame( 2, "Domain=RIGHT" ) );
      if( IS( "fs-tree-reversed" ) ) {
         astSetI( fs, "Base", 3 );
         astSetI( fs, "Current", 2 );
      } else {
         astAddFrame( fs, 3, matrix2( 0.6, -0.8, 0.8, 0.6 ), astFrame( 2, "Domain=LEAF" ) );
         astSetI( fs, "Base", 2 );
         astSetI( fs, "Current", 4 );
      }
      return (AstObject *) fs;
   }

/* An inverted diagonal MatrixMap with a zero on its diagonal, whose
   matrix holds a bad value for the reciprocal of the zero; alone, in a
   FrameSet, and before a ShiftMap; and the same MatrixMap uninverted, whose
   matrix holds the zero. */
   if( !strncmp( n, "matrixmap-diag-zero", 19 ) ||
       !strncmp( n, "plain-matrixmap-diag-zero", 25 ) ||
       IS( "plain-affine-diag-zero-inverted" ) ) {
      double diag[ 2 ] = { 2.0, 0.0 };
      AstMapping *map = (AstMapping *) astMatrixMap( 2, 2, 1, diag, " " );
      if( strstr( n, "-inverted" ) ) astInvert( map );
      if( IS( "plain-affine-diag-zero-inverted" ) ) {
         s[ 0 ] = 1.0;
         s[ 1 ] = 2.0;
         map = cmp( map, shiftn( 2, s ), 1 );
      }
      if( !strncmp( n, "plain-", 6 ) ) return plain( map );
      return (AstObject *) map;
   }

/* A CmpMap written once while inverted, which leaves the CmpMap marked as
   not equivalent to a single ASDF transform, and then inverted back. */
   if( IS( "notasdf-affine-after-inverted-write" ) ) {
      AstMapping *map;
      AstYamlChan *ch;
      s[ 0 ] = 100.0;
      s[ 1 ] = -50.0;
      map = inverted( cmp( matrix2( 0.6, -0.8, 0.8, 0.6 ), shiftn( 2, s ), 1 ) );
      ch = astYamlChan( NULL, discard, " " );
      astWrite( ch, map );
      astAnnul( ch );
      astInvert( map );
      return (AstObject *) map;
   }

/* The affine of notasdf-component-affine, written inverted alone after the
   series CmpMap holding it has been written. */
   if( IS( "notasdf-component-after-write" ) ) {
      AstMapping *g = affine_component();
      AstMapping *c = inverted( cmp( astClone( g ), (AstMapping *) astUnitMap( 1, " " ), 0 ) );
      AstMapping *p = cmp( c, zoom( 3, 2.0 ), 1 );
      AstYamlChan *ch = astYamlChan( NULL, discard, " " );
      astWrite( ch, p );
      astAnnul( ch );
      astAnnul( p );
      astInvert( g );
      return (AstObject *) g;
   }

/* A CmpMap with an Ident holding an inverted affine, written after it
   has been written once and after another CmpMap holding the same affine
   in its forward direction has been written. */
   if( IS( "ident-affine-after-write" ) ) {
      AstMapping *g = affine_component();
      AstMapping *p, *q;
      AstYamlChan *ch;
      p = cmp( astClone( inverted( g ) ), zoom( 2, 2.0 ), 1 );
      astSetC( p, "Ident", "keep" );
      astInvert( g );
      q = cmp( astClone( g ), zoom( 2, 3.0 ), 1 );
      ch = astYamlChan( NULL, discard, " " );
      astWrite( ch, p );
      astWrite( ch, q );
      astAnnul( ch );
      astAnnul( q );
      astAnnul( g );
      return (AstObject *) p;
   }

/* A CmpMap holding one diagonal MatrixMap in two places, in its two
   directions, next to each other, followed by a MatrixMap and a ShiftMap
   that form an affine. */
   if( IS( "repeated-matrixmap" ) ) {
      double diag[ 2 ] = { 2.0, 3.0 };
      AstMapping *d = (AstMapping *) astMatrixMap( 2, 2, 1, diag, " " );
      AstMapping *h1, *h;
      s[ 0 ] = 1.0;
      s[ 1 ] = 2.0;
      astInvert( d );
      h1 = cmp( astClone( d ), matrix2( 0.6, -0.8, 0.8, 0.6 ), 1 );
      astInvert( d );
      h = cmp( h1, shiftn( 2, s ), 1 );
      return (AstObject *) cmp( d, h, 1 );
   }

/* The Mapping of the FrameSet of the corpus document fitswcs_imaging.asdf,
   as read, inverted. */
   if( IS( "fitswcs-imaging-inverted" ) ) {
      AstFrameSet *fs;
      AstMapping *map = NULL;
      AstYamlChan *ch = astYamlChan( NULL, NULL, " " );
      char path[ 4200 ];
      snprintf( path, sizeof path, "%s../fixtures/yaml/fitswcs_imaging.asdf", case_dir );
      astSetC( ch, "SourceFile", path );
      fs = (AstFrameSet *) astRead( ch );
      astAnnul( ch );
      if( fs ) {
         map = astGetMapping( fs, AST__BASE, AST__CURRENT );
         astAnnul( fs );
         astInvert( map );
      }
      return (AstObject *) map;
   }

/* ID and Ident */
   if( IS( "names-none" ) ) return names( 0, 0 );
   if( IS( "names-id" ) ) return names( 1, 0 );
   if( IS( "names-ident" ) ) return names( 0, 1 );
   if( IS( "names-both" ) ) return names( 1, 1 );

/* Numbers */
   for( i = 0; i < NVALUE; i++ ) {
      snprintf( name, sizeof name, "value-%s-shift", values[ i ].name );
      if( IS( name ) ) return plain( shift1( value_of( i ) ) );
      snprintf( name, sizeof name, "value-%s-matrix", values[ i ].name );
      if( IS( name ) ) return plain( matrix2( value_of( i ), 1.0, -1.0, 2.0 ) );
   }

/* Strings */
   for( i = 0; i < NSTRING; i++ ) {
      for( j = 0; j < NSTRATT; j++ ) {
         snprintf( name, sizeof name, "string-%s-%s", strings[ i ].name,
                   string_attributes[ j ] );
         if( IS( name ) ) return string_object( string_attributes[ j ],
                                                strings[ i ].value );
      }
   }

/* Sizes */
   if( !strncmp( n, "size-poly-", 10 ) ) {
      char *end;
      AstMapping *map = size_poly( (int) strtol( n + 10, &end, 10 ) );
      AstFrame *base = pixel( 1 );
      if( !strncmp( end, "-dom", 4 ) ) {
         int len = atoi( end + 4 );
         strcpy( name, "PIXEL" );
         memset( name + 5, 'X', len );
         name[ 5 + len ] = 0;
         astSetC( base, "Domain", name );
      }
      return fs2( base, map, world( 1 ) );
   }
   if( !strncmp( n, "size-chain-", 11 ) ) return plain( size_chain( atoi( n + 11 ) ) );

#undef IS
   return NULL;
}

/* ------------------------------------------------------------------------
 * The modes.
 * ---------------------------------------------------------------------- */

/* Write "obj" as ASDF to the file "path"; 1 if it was written. */
static int write_asdf( AstObject *obj, const char *path ) {
   AstYamlChan *ch;
   int nobj;
   ch = astYamlChan( NULL, NULL, " " );
   astSetC( ch, "SinkFile", path );
   nobj = astWrite( ch, obj );
   astAnnul( ch );
   return nobj == 1;
}

static void print_name( const char *name ) {
   printf( "%s\n", name );
}

static const char *dump_dir;
static int dump_failed;

static void dump_one( const char *name ) {
   AstChannel *ch;
   AstObject *obj;
   char path[ 4096 ];
   astBegin;
   obj = build( name );
   if( !obj || !astOK ) {
      fprintf( stderr, "yaml_write_probe: cannot build %s\n", name );
      astClearStatus;
      dump_failed = 1;
   } else {
      snprintf( path, sizeof path, "%s/%s.native", dump_dir, name );
      ch = astChannel( NULL, NULL, " " );
      astSetC( ch, "SinkFile", path );
      if( astWrite( ch, obj ) != 1 || !astOK ) {
         fprintf( stderr, "yaml_write_probe: cannot dump %s\n", name );
         astClearStatus;
         dump_failed = 1;
      }
      astAnnul( ch );
   }
   astEnd;
}

/* A row of cases.txt. */
typedef struct {
   char name[ 256 ];
   char input[ 4096 ];
   char root[ 32 ];
   char expect[ 32 ];
   int indent;
   int preservename;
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
      row->indent = -1;
      row->preservename = -1;
      while( ( tok = strtok_r( NULL, " \t\r\n", &save ) ) && tok[ 0 ] != '#' ) {
         if( !strncmp( tok, "input=", 6 ) ) {
            snprintf( row->input, sizeof row->input, "%s", tok + 6 );
         } else if( !strncmp( tok, "root=", 5 ) ) {
            snprintf( row->root, sizeof row->root, "%s", tok + 5 );
         } else if( !strncmp( tok, "expect=", 7 ) ) {
            snprintf( row->expect, sizeof row->expect, "%s", tok + 7 );
         } else if( !strncmp( tok, "indent=", 7 ) ) {
            row->indent = atoi( tok + 7 );
         } else if( !strncmp( tok, "preservename=", 13 ) ) {
            row->preservename = atoi( tok + 13 );
         } else {
            fprintf( stderr, "%s: case %s: unknown field %s\n", path, name, tok );
            exit( 2 );
         }
      }
   }
   fclose( fd );
   return found;
}

static AstYamlChan *yamlchan( const Row *row ) {
   AstYamlChan *ch = astYamlChan( NULL, sink, " " );
   if( row->indent >= 0 ) astSetI( ch, "Indent", row->indent );
   if( row->preservename >= 0 ) astSetI( ch, "PreserveName", row->preservename );
   return ch;
}

/* Write "obj" through a YamlChan with the row's settings. The lines are
   returned in "lines", the status in "code" and the return value of
   astWrite is returned. The status is cleared. */
static int write_once( const Row *row, AstObject *obj, Lines *lines, int *code ) {
   AstYamlChan *ch;
   int nobj;
   reset_err();
   ch = yamlchan( row );
   astSetPutErr( capture_err );
   nobj = astWrite( ch, obj );
   astSetPutErr( NULL );
   *code = astStatus;
   astClearStatus;
   astAnnul( ch );
   *lines = take_lines();
   return nobj;
}

static const char *outcome( int nobj, int code, const Lines *lines ) {
   if( code ) return "error";
   if( nobj == 1 ) return "asdf";
   if( nobj == 0 && lines->n == 0 ) return "nothing";
   return "other";
}

/* Print the first line at which two texts differ. */
static void note_difference( const char *name, const char *what,
                             const char *a, const char *b ) {
   int line = 1;
   const char *pa = a, *pb = b;
   while( *pa && *pa == *pb ) {
      if( *pa == '\n' ) line++;
      pa++;
      pb++;
   }
   printf( "NOTE %s: %s differs from line %d\n", name, what, line );
}

static int run_case( const char *cases, const char *name, const char *outdir ) {
   AstChannel *ch;
   AstObject *obj;
   AstYamlChan *rch;
   AstObject *back;
   FILE *fd;
   Lines first, second;
   Row row;
   char *after1, *after2, *before;
   char base[ 4096 ];
   char path[ 4096 ];
   char *slash;
   const char *got;
   const char *got2;
   int code, code2, nobj, nobj2;
   int ok;
   int i;

   if( !find_row( cases, name, &row ) ) {
      fprintf( stderr, "%s: no case %s\n", cases, name );
      return 2;
   }

/* Obtain the Object. */
   if( !strncmp( row.input, "native:", 7 ) ) {
      snprintf( base, sizeof base, "%s", cases );
      slash = strrchr( base, '/' );
      if( slash ) {
         slash[ 1 ] = 0;
      } else {
         base[ 0 ] = 0;
      }
      snprintf( path, sizeof path, "%s%s", base, row.input + 7 );
      ch = astChannel( NULL, NULL, " " );
      astSetC( ch, "SourceFile", path );
      obj = astRead( ch );
      astAnnul( ch );
   } else if( !strcmp( row.input, "built" ) ) {
      snprintf( case_dir, sizeof case_dir, "%s", cases );
      slash = strrchr( case_dir, '/' );
      if( slash ) {
         slash[ 1 ] = 0;
      } else {
         case_dir[ 0 ] = 0;
      }
      obj = build( name );
   } else {
      fprintf( stderr, "case %s: bad input %s\n", name, row.input );
      return 2;
   }
   if( !obj || !astOK ) {
      fprintf( stderr, "case %s: no Object from %s\n", name, row.input );
      return 2;
   }
   if( !strcmp( row.root, "frameset" ) ? !astIsAFrameSet( obj ) :
       !strcmp( row.root, "frame" ) ? ( !astIsAFrame( obj ) || astIsAFrameSet( obj ) ) :
       !strcmp( row.root, "mapping" ) ? ( !astIsAMapping( obj ) || astIsAFrame( obj ) ) : 1 ) {
      fprintf( stderr, "case %s: a %s is not root=%s\n", name,
               astGetC( obj, "Class" ), row.root );
      return 2;
   }

/* Write it twice, comparing its dump before and after each write. */
   before = astToString( obj );
   nobj = write_once( &row, obj, &first, &code );
   after1 = astToString( obj );
   nobj2 = write_once( &row, obj, &second, &code2 );
   after2 = astToString( obj );
   if( strcmp( before, after1 ) ) {
      note_difference( name, "the Native dump after the first write", before, after1 );
   }
   if( strcmp( after1, after2 ) ) {
      note_difference( name, "the Native dump after the second write", after1, after2 );
   }
   got = outcome( nobj, code, &first );
   got2 = outcome( nobj2, code2, &second );
   if( strcmp( got, got2 ) || code != code2 || !same_lines( &first, &second ) ) {
      printf( "NOTE %s: the second write gives %s (%d lines), the first %s (%d lines)\n",
              name, got2, second.n, got, first.n );
      for( i = 0; i < first.n && i < second.n; i++ ) {
         if( strcmp( first.line[ i ], second.line[ i ] ) ) {
            printf( "NOTE %s: the two writes first differ at line %d\n", name, i + 1 );
            break;
         }
      }
   }
   if( code && first.n ) {
      printf( "NOTE %s: the failed write left %d lines in the sink\n", name, first.n );
   }

/* Record the first write. */
   if( !strcmp( got, "error" ) ) {
      snprintf( path, sizeof path, "%s/%s.error", outdir, name );
      write_error( path, code );
   } else if( !strcmp( got, "asdf" ) ) {
      snprintf( path, sizeof path, "%s/%s.asdf", outdir, name );
      fd = fopen( path, "w" );
      if( !fd ) {
         perror( path );
         return 2;
      }
      for( i = 0; i < first.n; i++ ) fprintf( fd, "%s\n", first.line[ i ] );
      fclose( fd );

/* Read it back. */
      reset_err();
      rch = astYamlChan( NULL, NULL, " " );
      if( row.preservename >= 0 ) astSetI( rch, "PreserveName", row.preservename );
      astSetC( rch, "SourceFile", path );
      astSetPutErr( capture_err );
      back = astRead( rch );
      astSetPutErr( NULL );
      code = astStatus;
      astClearStatus;
      astAnnul( rch );
      if( code || !back ) {
         snprintf( path, sizeof path, "%s/%s.readback.error", outdir, name );
         if( code ) {
            write_error( path, code );
         } else {
            fd = fopen( path, "w" );
            if( fd ) {
               fprintf( fd, "NULL\n" );
               fclose( fd );
            }
         }
      } else {
         snprintf( path, sizeof path, "%s/%s.readback.native", outdir, name );
         ch = astChannel( NULL, NULL, " " );
         astSetC( ch, "SinkFile", path );
         ok = astWrite( ch, back ) == 1 && astOK;
         astAnnul( ch );
         astAnnul( back );
         if( !ok ) {
            fprintf( stderr, "%s: the Object read back could not be written "
                     "to %s\n", name, path );
            return 2;
         }
      }
   }

   printf( "OUTCOME %s %s\n", name, got );
   free_lines( &first );
   free_lines( &second );
   astFree( before );
   astFree( after1 );
   astFree( after2 );
   astAnnul( obj );
   return strcmp( got, row.expect ) ? 3 : 0;
}

int main( int argc, char **argv ) {
   int i;
   int ok;
   int result;
   int status = 0;

   if( argc == 2 && !strcmp( argv[ 1 ], "--list" ) ) {
      for_each_name( print_name );
      return 0;
   }
   if( argc >= 3 && !strcmp( argv[ 1 ], "--dump" ) ) {
      dump_dir = argv[ 2 ];
      for( i = 3; i < argc; i++ ) dump_one( argv[ i ] );
      return dump_failed ? 1 : 0;
   }
   if( argc == 5 && !strcmp( argv[ 1 ], "--case" ) ) {
      astBegin;
      result = run_case( argv[ 2 ], argv[ 3 ], argv[ 4 ] );
      astEnd;
      return result;
   }
   if( argc != 3 || argv[ 1 ][ 0 ] == '-' ) {
      fprintf( stderr, "usage: %s <case> <document.asdf>\n"
                       "       %s --list\n"
                       "       %s --dump <directory> <name>...\n"
                       "       %s --case <cases.txt> <case> <directory>\n",
               argv[ 0 ], argv[ 0 ], argv[ 0 ], argv[ 0 ] );
      return 2;
   }

   astWatch( &status );
   astBegin;
   ok = 0;
   if( !strcmp( argv[ 1 ], "fitswcs-handbuilt" ) ) {
      ok = write_asdf( (AstObject *) fitswcs_handbuilt(), argv[ 2 ] );
   } else if( !strcmp( argv[ 1 ], "divide-handbuilt" ) ) {
      ok = write_asdf( (AstObject *) divide_handbuilt(), argv[ 2 ] );
   } else {
      fprintf( stderr, "%s: no case %s\n", argv[ 0 ], argv[ 1 ] );
   }
   astEnd;
   return ( ok && astOK ) ? 0 : 1;
}
