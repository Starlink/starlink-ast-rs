/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* plot3d_construct_probe -- build Plot3Ds as astPlot3D builds them
 * (plot3d.c astInitPlot3D_, Fset3D, CreatePlots, SplitFrameSet,
 * SetPlotAttr, StoreAxisInfo, ChangeRootCorner) from assorted Frames and
 * FrameSets, and capture what each holds: the FrameSet of its Plot part,
 * the axis bookkeeping, and for each of the three inner Plots its graphics
 * box, reversal flags, Frames and the attributes construction sets; plus
 * points transformed through the Plot3D (plot3d.c Transform, which uses the
 * FrameSet's Mapping, without Plot's normalisation). Constructions C
 * rejects are recorded with their status and messages.
 *
 * The inner Plots and the bookkeeping are not reachable through the public
 * interface, so the probe is built as a class implementation is: astCLASS is
 * defined and the internal headers are included. The library is built with
 * threads (cmake's default), which changes the layout of every object, so
 * THREAD_SAFE is defined to match. The probe defines astPutErr itself to
 * collect the messages, so it does not link libast_err.
 *
 * Prints Rust source for crates/starlink-ast/tests/plot3d_construct_oracle/cases.rs.
 * Build in reference/starlink-ast/build (configured with
 * -DCMAKE_C_FLAGS=-ffp-contract=off) and run from
 * crates/starlink-ast/tests/fixtures, whose files it reads:
 *
 *   cc -ffp-contract=off -O3 -DHAVE_CONFIG_H -I. -Isrc -I../src -I.. \
 *      ../../../tools/oracle_fixtures/plot3d_construct_probe.c ../src/grf_log.c \
 *      -L. -last -last_pal -last_cminpack -last_grf3d -lm -Wl,-rpath,$PWD \
 *      -o ../../../tools/oracle_fixtures/plot3d_construct_probe
 *   cd ../../../crates/starlink-ast/tests/fixtures && \
 *      ../../../../tools/oracle_fixtures/plot3d_construct_probe \
 *      > ../plot3d_construct_oracle/cases.rs
 *
 * The stub 3D graphics library is enough: nothing is drawn, and the
 * invisible grids ChangeRootCorner runs to find each inner Plot's default
 * Edge ask the graphics only for capabilities and scales, which Plot3D
 * answers itself.
 */
#define THREAD_SAFE
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ast_err.h"
#define astCLASS plot3d_construct_probe
#include "object.h"
#include "channel.h"
#include "fitschan.h"
#include "frame.h"
#include "frameset.h"
#include "cmpframe.h"
#include "skyframe.h"
#include "unitmap.h"
#include "matrixmap.h"
#include "plot.h"
#include "plot3d.h"

static int status_value = 0;
static int *status = &status_value;

#define MAXMSG 8
static char msgs[ MAXMSG ][ 300 ];
static int nmsg = 0;

void astPutErr_( int status_value, const char *message ) {
   (void) status_value;
   if( !strncmp( message, "AST: Error", 10 ) ) return;
   if( nmsg < MAXMSG ) {
      snprintf( msgs[ nmsg ], sizeof( msgs[ nmsg ] ), "%s", message );
      nmsg++;
   }
}

static void flit( double value ) {
   char buf[ 40 ];
   if( value == AST__BAD ) { fputs( "BAD", stdout ); return; }
   if( isnan( value ) ) { fputs( "f64::NAN", stdout ); return; }
   snprintf( buf, sizeof( buf ), "%.17g", value );
   fputs( buf, stdout );
   if( !strpbrk( buf, ".en" ) ) fputs( ".0", stdout );
}

static void flit32( float value ) {
   if( isnan( value ) ) { fputs( "f32::NAN", stdout ); return; }
   flit( (double) value );
}

static void rstr( const char *s ) {
   putchar( '"' );
   for( ; *s; s++ ) {
      if( *s == '"' || *s == '\\' ) putchar( '\\' );
      putchar( *s );
   }
   putchar( '"' );
}

static const char *flag( int set, int value ) {
   if( !set ) return "None";
   return value ? "Some(true)" : "Some(false)";
}

/* A FrameSet read from a FITS header file. */
static AstFrameSet *read_head( const char *path ) {
   char line[ 200 ];
   FILE *fp = fopen( path, "r" );
   AstFitsChan *fc = astFitsChan( NULL, NULL, "", status );
   AstFrameSet *fs;
   if( !fp ) { fprintf( stderr, "cannot open %s\n", path ); exit( 1 ); }
   while( fgets( line, sizeof( line ), fp ) ) {
      line[ strcspn( line, "\n" ) ] = 0;
      astPutFits( fc, line, 0 );
   }
   fclose( fp );
   astClear( fc, "Card" );
   fs = astRead( fc );
   fc = astAnnul( fc );
   return fs;
}

/* An object read from a Native dump. */
static AstObject *read_ast( const char *path ) {
   char opts[ 300 ];
   AstChannel *ch;
   AstObject *obj;
   snprintf( opts, sizeof( opts ), "SourceFile=%s", path );
   ch = astChannel( NULL, NULL, "%s", status, opts );
   obj = astRead( ch );
   ch = astAnnul( ch );
   if( !obj ) { fprintf( stderr, "cannot read %s\n", path ); exit( 1 ); }
   return obj;
}

static const float test1_g[ 6 ] = { -1.0f, -1.0f, -1.0f, 1.0f, 1.0f, 1.0f };
static const double test1_b[ 6 ] = { 0.5, 0.5, 0.5, 155.5, 107.5, 1640.5 };

/* The Frame (or FrameSet) a case id names, or NULL for the default. */
static AstObject *make_frame( const char *id ) {
   if( !strcmp( id, "null" ) ) return NULL;
   if( !strcmp( id, "frame3" ) ) return (AstObject *) astFrame( 3, "Domain=CUBE", status );
   if( !strcmp( id, "frame4" ) ) return (AstObject *) astFrame( 4, "Domain=HYPER", status );
   if( !strcmp( id, "frame2" ) ) return (AstObject *) astFrame( 2, "", status );
   if( !strcmp( id, "test1" ) ) return read_ast( "programs/testplot3d/plot3d-test1.ast" );
   if( !strcmp( id, "cube" ) ) return (AstObject *) read_head( "wcsconv/inputs/skyspec3d.head" );
   if( !strcmp( id, "cube_perm" ) ) {
      /* Spectral axis first, then RA and Dec, in both the pixel and the
         world Frames. */
      int perm[ 3 ] = { 2, 0, 1 };
      AstFrameSet *fs = read_head( "wcsconv/inputs/skyspec3d.head" );
      int ci = astGetCurrent( fs );
      astSetCurrent( fs, astGetBase( fs ) );
      astPermAxes( fs, perm );
      astSetCurrent( fs, ci );
      astPermAxes( fs, perm );
      return (AstObject *) fs;
   }
   if( !strcmp( id, "skywrap" ) ) {
      AstFrame *b = astFrame( 3, "Domain=PIX", status );
      AstFrame *s = (AstFrame *) astSkyFrame( "", status );
      AstFrame *f = astFrame( 1, "Domain=EXTRA", status );
      AstFrame *c = (AstFrame *) astCmpFrame( s, f, "", status );
      AstMapping *m = (AstMapping *) astUnitMap( 3, "", status );
      AstFrameSet *fs = astFrameSet( b, "", status );
      astAddFrame( fs, AST__BASE, m, c );
      b = astAnnul( b ); s = astAnnul( s ); f = astAnnul( f );
      c = astAnnul( c ); m = astAnnul( m );
      return (AstObject *) fs;
   }
   if( !strcmp( id, "matrix" ) ) {
      double mat[ 9 ] = { 1.0, 0.5, 0.25, 0.5, 1.0, 0.5, 0.25, 0.5, 1.0 };
      AstFrame *b = astFrame( 3, "Domain=PIX", status );
      AstFrame *w = astFrame( 3, "Domain=WORLD", status );
      AstMapping *m = (AstMapping *) astMatrixMap( 3, 3, 0, mat, "", status );
      AstFrameSet *fs = astFrameSet( b, "", status );
      astAddFrame( fs, AST__BASE, m, w );
      b = astAnnul( b ); w = astAnnul( w ); m = astAnnul( m );
      return (AstObject *) fs;
   }
   if( !strcmp( id, "plot3d_of_plot3d" ) ) {
      AstObject *fs = read_ast( "programs/testplot3d/plot3d-test1.ast" );
      AstObject *p = (AstObject *) astPlot3D( fs, test1_g, test1_b, "", status );
      fs = astAnnul( fs );
      return p;
   }
   if( !strcmp( id, "region" ) ) return read_ast( "plot3d/inputs/box3d.ast" );
   fprintf( stderr, "unknown frame id %s\n", id );
   exit( 1 );
}

struct construct_case { const char *id; float g[ 6 ]; double b[ 6 ]; };
static const struct construct_case cases[] = {
   { "null", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { 0.0, 0.0, 0.0, 10.0, 20.0, 30.0 } },
   { "frame3", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { 0.0, 0.0, 0.0, 10.0, 20.0, 30.0 } },
   { "frame3", { 1.0f, 0.0f, 1.0f, 0.0f, 1.0f, 0.0f }, { 0.0, 0.0, 0.0, 10.0, 20.0, 30.0 } },
   { "frame4", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { 0.0, 0.0, 0.0, 10.0, 20.0, 30.0 } },
   { "test1", { -1.0f, -1.0f, -1.0f, 1.0f, 1.0f, 1.0f }, { 0.5, 0.5, 0.5, 155.5, 107.5, 1640.5 } },
   { "cube", { -1.0f, -1.0f, -1.0f, 1.0f, 1.0f, 1.0f }, { 0.5, 0.5, 0.5, 100.5, 100.5, 100.5 } },
   { "cube_perm", { -1.0f, -1.0f, -1.0f, 1.0f, 1.0f, 1.0f }, { 0.5, 0.5, 0.5, 100.5, 100.5, 100.5 } },
   { "skywrap", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { 6.0, -0.5, 0.0, 7.0, 0.5, 1.0 } },
   { "plot3d_of_plot3d", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { -1.0, -1.0, -1.0, 1.0, 1.0, 1.0 } },
   { "region", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { 0.5, 0.5, 0.5, 155.5, 107.5, 1640.5 } },
};
#define NCASE ( (int)( sizeof( cases ) / sizeof( cases[ 0 ] ) ) )

/* Constructions C rejects. */
static const struct construct_case refusals[] = {
   { "frame2", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { 0.0, 0.0, 0.0, 10.0, 20.0, 30.0 } },
   { "matrix", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { 0.0, 0.0, 0.0, 10.0, 20.0, 30.0 } },
   { "frame3", { 0.0f, 0.0f, NAN, 1.0f, 1.0f, 1.0f }, { 0.0, 0.0, 0.0, 10.0, 20.0, 30.0 } },
   { "frame3", { 0.0f, 0.0f, 0.0f, 1.0f, 0.0f, 1.0f }, { 0.0, 0.0, 0.0, 10.0, 20.0, 30.0 } },
   { "frame3", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { 0.0, 0.0, 0.0, 10.0, AST__BAD, 30.0 } },
};
#define NREFUSAL ( (int)( sizeof( refusals ) / sizeof( refusals[ 0 ] ) ) )

/* Where along each graphics axis, as a fraction of the box, the five points
   transformed through each Plot3D lie. */
static const double frac[ 5 ][ 3 ] = {
   { 0.0, 0.0, 0.0 }, { 1.0, 1.0, 1.0 }, { 0.5, 0.5, 0.5 },
   { 0.25, 0.75, 0.1 }, { 0.9, 0.2, 0.6 },
};

static const char *edge_name( int edge ) {
   switch( edge ) {
   case 0: return "\"left\"";
   case 1: return "\"top\"";
   case 2: return "\"right\"";
   case 3: return "\"bottom\"";
   default: return "\"<bad>\"";
   }
}

static void print_inner( const char *name, AstPlot *plot ) {
   AstFrame *cur = astGetFrame( plot, AST__CURRENT );
   int ax;
   printf( "            // %s\n            Inner {\n                bounds: [", name );
   flit( plot->xlo ); printf( ", " ); flit( plot->ylo ); printf( ", " );
   flit( plot->xhi ); printf( ", " ); flit( plot->yhi );
   printf( "],\n                reversed: [%s, %s],\n",
           plot->xrev ? "true" : "false", plot->yrev ? "true" : "false" );
   printf( "                plot_box: [" );
   for( ax = 0; ax < 4; ax++ ) { if( ax ) printf( ", " ); flit( plot->bbox[ ax ] ); }
   printf( "],\n                nframe: %d,\n                base: %d,\n"
           "                current: %d,\n                current_domain: ",
           astGetNframe( plot ), astGetBase( plot ), astGetCurrent( plot ) );
   rstr( astGetDomain( cur ) );
   printf( ",\n                current_class: " ); rstr( astGetClass( cur ) );
   printf( ",\n                current_naxes: %d,\n", astGetNaxes( cur ) );
   printf( "                edge: [" );
   for( ax = 0; ax < 2; ax++ ) {
      if( ax ) printf( ", " );
      if( astTestEdge( plot, ax ) ) {
         printf( "Some(%s)", edge_name( astGetEdge( plot, ax ) ) );
      } else {
         printf( "None" );
      }
   }
   printf( "],\n                num_lab: [%s, %s],\n",
           flag( astTestNumLab( plot, 0 ), astGetNumLab( plot, 0 ) ),
           flag( astTestNumLab( plot, 1 ), astGetNumLab( plot, 1 ) ) );
   printf( "                text_lab: [%s, %s],\n",
           flag( astTestTextLab( plot, 0 ), astGetTextLab( plot, 0 ) ),
           flag( astTestTextLab( plot, 1 ), astGetTextLab( plot, 1 ) ) );
   printf( "                label_units: [%s, %s],\n",
           flag( astTestLabelUnits( plot, 0 ), astGetLabelUnits( plot, 0 ) ),
           flag( astTestLabelUnits( plot, 1 ), astGetLabelUnits( plot, 1 ) ) );
   printf( "                draw_axes: [%s, %s],\n",
           flag( astTestDrawAxes( plot, 0 ), astGetDrawAxes( plot, 0 ) ),
           flag( astTestDrawAxes( plot, 1 ), astGetDrawAxes( plot, 1 ) ) );
   printf( "                draw_title: %s,\n",
           flag( astTestDrawTitle( plot ), astGetDrawTitle( plot ) ) );
   printf( "                border: %s,\n",
           flag( astTestBorder( plot ), astGetBorder( plot ) ) );
   printf( "                grf: %s,\n            },\n",
           flag( astTestGrf( plot ), astGetGrf( plot ) ) );
   cur = astAnnul( cur );
}

static void print_box( const float g[ 6 ], const double b[ 6 ] ) {
   int j;
   printf( "        graphbox: [" );
   for( j = 0; j < 6; j++ ) { if( j ) printf( ", " ); flit32( g[ j ] ); }
   printf( "],\n        basebox: [" );
   for( j = 0; j < 6; j++ ) { if( j ) printf( ", " ); flit( b[ j ] ); }
   printf( "],\n" );
}

static void print_construct( const struct construct_case *c, AstPlot3D *p ) {
   int nf = astGetNframe( p ), nout = astGetNout( p ), i, j, k;
   double in[ 15 ], *out, back[ 15 ];
   printf( "    Construct {\n        id: " ); rstr( c->id ); printf( ",\n" );
   print_box( c->g, c->b );
   printf( "        nframe: %d,\n        base: %d,\n        current: %d,\n"
           "        domains: &[", nf, astGetBase( p ), astGetCurrent( p ) );
   for( j = 1; j <= nf; j++ ) {
      AstFrame *f = astGetFrame( p, j );
      if( j > 1 ) printf( ", " );
      rstr( astGetDomain( f ) );
      f = astAnnul( f );
   }
   printf( "],\n        gbox: [" );
   for( j = 0; j < 6; j++ ) { if( j ) printf( ", " ); flit( p->gbox[ j ] ); }
   printf( "],\n        part_bounds: [" );
   flit( p->plot.xlo ); printf( ", " ); flit( p->plot.ylo ); printf( ", " );
   flit( p->plot.xhi ); printf( ", " ); flit( p->plot.yhi );
   printf( "],\n        part_grf: %s,\n", flag( astTestGrf( p ), astGetGrf( p ) ) );
   printf( "        pix_frame: %d,\n        base_plot: %d,\n", p->pix_frame, p->baseplot );
   printf( "        axis_plot: [[%d, %d, %d], [%d, %d, %d]],\n",
           p->axis_plot1[ 0 ], p->axis_plot1[ 1 ], p->axis_plot1[ 2 ],
           p->axis_plot2[ 0 ], p->axis_plot2[ 1 ], p->axis_plot2[ 2 ] );
   printf( "        axis_index: [[%d, %d, %d], [%d, %d, %d]],\n",
           p->axis_index1[ 0 ], p->axis_index1[ 1 ], p->axis_index1[ 2 ],
           p->axis_index2[ 0 ], p->axis_index2[ 1 ], p->axis_index2[ 2 ] );
   printf( "        root_corner_set: %s,\n", p->rootcorner == -1 ? "false" : "true" );
   printf( "        planes: [\n" );
   print_inner( "XY", p->plotxy );
   print_inner( "XZ", p->plotxz );
   print_inner( "YZ", p->plotyz );
   printf( "        ],\n" );

   /* Transform the graphics points forward through the Plot3D and back. */
   for( i = 0; i < 5; i++ ) {
      for( k = 0; k < 3; k++ ) {
         in[ k*5 + i ] = p->gbox[ k ] + frac[ i ][ k ]*( p->gbox[ k + 3 ] - p->gbox[ k ] );
      }
   }
   out = malloc( sizeof( double )*5*nout );
   astTranN( p, 5, 3, 5, in, 1, nout, 5, out );
   astTranN( p, 5, nout, 5, out, 0, 3, 5, back );
   printf( "        graphics: [" );
   for( i = 0; i < 5; i++ ) {
      printf( "%s[", i ? ", " : "" );
      for( k = 0; k < 3; k++ ) { if( k ) printf( ", " ); flit( in[ k*5 + i ] ); }
      printf( "]" );
   }
   printf( "],\n        forward: &[" );
   for( i = 0; i < 5; i++ ) {
      printf( "%s&[", i ? ", " : "" );
      for( k = 0; k < nout; k++ ) { if( k ) printf( ", " ); flit( out[ k*5 + i ] ); }
      printf( "]" );
   }
   printf( "],\n        inverse: [" );
   for( i = 0; i < 5; i++ ) {
      printf( "%s[", i ? ", " : "" );
      for( k = 0; k < 3; k++ ) { if( k ) printf( ", " ); flit( back[ k*5 + i ] ); }
      printf( "]" );
   }
   printf( "],\n    },\n" );
   free( out );
}

static const char *code_name( int code ) {
   if( code == AST__NAXIN ) return "Naxin";
   if( code == AST__3DFSET ) return "Threedfset";
   if( code == AST__BADBX ) return "Badbx";
   fprintf( stderr, "unexpected status %d\n", code );
   exit( 1 );
}

int main( void ) {
   int i, j;
   astWatch( status );

   printf( "// Generated by tools/oracle_fixtures/plot3d_construct_probe.c.\n"
           "// Do not edit.\n\n"
           "#![allow(clippy::excessive_precision, clippy::approx_constant)]\n\n"
           "/// The bad value, `AST__BAD`.\n"
           "pub const BAD: f64 = -f64::MAX;\n\n"
           "/// One of the three Plots inside a Plot3D. An attribute is `None`\n"
           "/// when it is not set.\n"
           "pub struct Inner {\n"
           "    /// Xlo, Ylo, Xhi, Yhi.\n"
           "    pub bounds: [f64; 4],\n"
           "    pub reversed: [bool; 2],\n"
           "    /// The box in the base Frame of the FrameSet the Plot was built from.\n"
           "    pub plot_box: [f64; 4],\n"
           "    pub nframe: usize,\n"
           "    pub base: usize,\n"
           "    pub current: usize,\n"
           "    pub current_domain: &'static str,\n"
           "    pub current_class: &'static str,\n"
           "    pub current_naxes: usize,\n"
           "    pub edge: [Option<&'static str>; 2],\n"
           "    pub num_lab: [Option<bool>; 2],\n"
           "    pub text_lab: [Option<bool>; 2],\n"
           "    pub label_units: [Option<bool>; 2],\n"
           "    pub draw_axes: [Option<bool>; 2],\n"
           "    pub draw_title: Option<bool>,\n"
           "    pub border: Option<bool>,\n"
           "    pub grf: Option<bool>,\n"
           "}\n\n"
           "/// A Plot3D built from a Frame id with a graphics box and a base box.\n"
           "pub struct Construct {\n"
           "    pub id: &'static str,\n"
           "    pub graphbox: [f32; 6],\n"
           "    pub basebox: [f64; 6],\n"
           "    pub nframe: usize,\n"
           "    pub base: usize,\n"
           "    pub current: usize,\n"
           "    pub domains: &'static [&'static str],\n"
           "    pub gbox: [f64; 6],\n"
           "    /// Xlo, Ylo, Xhi, Yhi of the Plot part.\n"
           "    pub part_bounds: [f64; 4],\n"
           "    pub part_grf: Option<bool>,\n"
           "    pub pix_frame: usize,\n"
           "    pub base_plot: i32,\n"
           "    /// C's axis_plot1 and axis_plot2.\n"
           "    pub axis_plot: [[i32; 3]; 2],\n"
           "    /// C's axis_index1 and axis_index2.\n"
           "    pub axis_index: [[i32; 3]; 2],\n"
           "    pub root_corner_set: bool,\n"
           "    /// The XY, XZ and YZ Plots.\n"
           "    pub planes: [Inner; 3],\n"
           "    /// Graphics points, as (x, y, z).\n"
           "    pub graphics: [[f64; 3]; 5],\n"
           "    /// Those points transformed forward, one row per point.\n"
           "    pub forward: &'static [&'static [f64]],\n"
           "    /// The forward points transformed back.\n"
           "    pub inverse: [[f64; 3]; 5],\n"
           "}\n\n"
           "/// A construction C rejects: its status, as an `ErrorCode` variant\n"
           "/// name, and the messages it reports.\n"
           "pub struct Refusal {\n"
           "    pub id: &'static str,\n"
           "    pub graphbox: [f32; 6],\n"
           "    pub basebox: [f64; 6],\n"
           "    pub code: &'static str,\n"
           "    pub messages: &'static [&'static str],\n"
           "}\n\n"
           "pub const CONSTRUCT_CASES: &[Construct] = &[\n" );

   for( i = 0; i < NCASE; i++ ) {
      const struct construct_case *c = cases + i;
      AstObject *obj = make_frame( c->id );
      AstPlot3D *p = astPlot3D( obj, c->g, c->b, "", status );
      if( !astOK ) {
         fprintf( stderr, "case %d (%s) failed: %s\n", i, c->id, nmsg ? msgs[ 0 ] : "" );
         return 1;
      }
      print_construct( c, p );
      if( !astOK ) {
         fprintf( stderr, "case %d (%s) failed: %s\n", i, c->id, nmsg ? msgs[ 0 ] : "" );
         return 1;
      }
      p = astAnnul( p );
      if( obj ) obj = astAnnul( obj );
   }
   printf( "];\n\npub const REFUSAL_CASES: &[Refusal] = &[\n" );
   for( i = 0; i < NREFUSAL; i++ ) {
      const struct construct_case *c = refusals + i;
      AstObject *obj = make_frame( c->id );
      AstPlot3D *p;
      nmsg = 0;
      p = astPlot3D( obj, c->g, c->b, "", status );
      if( astOK ) {
         fprintf( stderr, "refusal %d (%s) was accepted\n", i, c->id );
         return 1;
      }
      printf( "    Refusal {\n        id: " ); rstr( c->id ); printf( ",\n" );
      print_box( c->g, c->b );
      printf( "        code: \"%s\",\n        messages: &[", code_name( *status ) );
      astClearStatus;
      for( j = 0; j < nmsg; j++ ) { if( j ) printf( ", " ); rstr( msgs[ j ] ); }
      printf( "],\n    },\n" );
      if( p ) p = astAnnul( p );
      if( obj ) obj = astAnnul( obj );
   }
   printf( "];\n" );
   return astOK ? 0 : 1;
}
