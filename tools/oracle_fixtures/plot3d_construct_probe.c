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
 * Then a Plot3D read from a dump that C wrote with Tol set and that was
 * edited to leave Tol out of the inner Plots, with the Tol each inner Plot
 * then has: astLoadPlot3D_ sets each Plot attribute the Plot part has set
 * again, which passes it on to the inner Plots (its COPY_ATTR lists).
 *
 * Then the FrameSet methods plot3d.c overrides or reaches through its
 * overrides (SetCurrent, ClearCurrent, RemoveFrame, with UpdatePlots), as
 * astSetCurrent, astClear( Current ), astAddFrame, astRemoveFrame and
 * astFindFrame reach them, each on a fresh Plot3D, with the same state
 * recorded afterwards; and the removal C refuses, with its messages.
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
 *      -L. -last -last_pal -last_cminpack -last_grf3d_log -lm -Wl,-rpath,$PWD \
 *      -o ../../../tools/oracle_fixtures/plot3d_construct_probe
 *   cd ../../../crates/starlink-ast/tests/fixtures && \
 *      ../../../../tools/oracle_fixtures/plot3d_construct_probe \
 *      > ../plot3d_construct_oracle/cases.rs
 *
 * The probe links the logging 3D graphics library, with no log open, as a
 * working 3D backend: nothing is drawn, and the invisible grids
 * ChangeRootCorner runs to find each inner Plot's default Edge ask the
 * graphics only for capabilities and scales, which Plot3D answers itself,
 * and for the style attributes of any element whose style is set, which the
 * stub library would refuse.
 */
#define THREAD_SAFE
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ast_err.h"
#define astCLASS plot3d_construct_probe
#include "memory.h"
#include "object.h"
#include "channel.h"
#include "fitschan.h"
#include "frame.h"
#include "frameset.h"
#include "cmpframe.h"
#include "skyframe.h"
#include "unitmap.h"
#include "permmap.h"
#include "matrixmap.h"
#include "zoommap.h"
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

/* A change made to a Plot3D: operations, separated by ";", on the Plot3D a
   construction case id builds (with the boxes of the first construction
   case of that id). */
struct change_case { const char *id; const char *op; };
static const struct change_case changes[] = {
   { "test1", "set_current:1" }, { "test1", "set_current:2" },
   { "test1", "set_current:3" }, { "test1", "set_current:4" },
   { "test1", "set_current:5" }, { "test1", "clear_current" },
   { "test1", "add_galactic" }, { "test1", "remove_frame:1" },
   { "test1", "remove_frame:current" }, { "test1", "find_frame:PIXEL" },
   { "cube", "set_current:1" }, { "cube", "set_current:2" },
   { "cube", "set_current:3" }, { "cube", "clear_current" },
   { "cube", "add_galactic" }, { "cube", "remove_frame:1" },
   { "cube", "remove_frame:current" }, { "cube", "find_frame:GRID" },
   { "cube_perm", "set_current:2" }, { "cube_perm", "find_frame:GRID" },
   { "cube", "add_perm" }, { "cube", "add_perm;set_current:3;find_frame:PERM" },
   { "test1", "add_frameset" }, { "cube", "add_frameset" },
   { "test1", "remap_zoom:3" }, { "cube", "remap_zoom:2" },
   { "cube", "remap_zoom:2;remap_zoom:2" },
   { "cube", "set_unit:3:GHz" },
   { "test1", "set_label:1:Sky longitude" },
   { "test1", "set_label:1:X;clear_label:1" },
   { "test1", "set_title:A new title" },
   { "test1", "set_digits:9" },
   { "test1", "set_epoch_mjd:50000" },
};
#define NCHANGE ( (int)( sizeof( changes ) / sizeof( changes[ 0 ] ) ) )

/* Changes C refuses. */
static const struct change_case change_refusals[] = {
   { "test1", "remove_frame:2" }, { "cube", "remove_frame:2" },
   { "frame4", "remove_frame:2" }, { "cube", "perm_axes:2,1,3" },
};
#define NCHANGEREF ( (int)( sizeof( change_refusals ) / sizeof( change_refusals[ 0 ] ) ) )

/* The construction case a change starts from. */
static const struct construct_case *change_base( const char *id ) {
   int i;
   for( i = 0; i < NCASE; i++ ) if( !strcmp( cases[ i ].id, id ) ) return cases + i;
   fprintf( stderr, "no construction case %s\n", id );
   exit( 1 );
}

/* Apply one operation of a change to a Plot3D. */
static void apply_op( AstPlot3D *p, const char *op ) {
   if( !strncmp( op, "set_current:", 12 ) ) {
      astSetCurrent( p, atoi( op + 12 ) );
   } else if( !strcmp( op, "clear_current" ) ) {
      astClear( p, "Current" );
   } else if( !strcmp( op, "add_galactic" ) ) {
      /* A Galactic sky with a 1-D Frame, joined to the current Frame by a
         UnitMap, made current. */
      AstFrame *s = (AstFrame *) astSkyFrame( "System=Galactic", status );
      AstFrame *f = astFrame( 1, "Domain=EXTRA", status );
      AstFrame *c = (AstFrame *) astCmpFrame( s, f, "", status );
      AstMapping *m = (AstMapping *) astUnitMap( 3, "", status );
      astAddFrame( p, AST__CURRENT, m, c );
      astSetCurrent( p, astGetNframe( p ) );
      s = astAnnul( s ); f = astAnnul( f ); c = astAnnul( c ); m = astAnnul( m );
   } else if( !strcmp( op, "add_frameset" ) ) {
      /* A FrameSet of a 3-D Frame and a Galactic sky with a 1-D Frame,
         merged through a UnitMap from the current Frame; astAddFrame makes
         its current Frame, the sky, current through the vtab. */
      AstFrame *b = astFrame( 3, "Domain=MERGED", status );
      AstFrame *s = (AstFrame *) astSkyFrame( "System=Galactic", status );
      AstFrame *f = astFrame( 1, "Domain=EXTRA", status );
      AstFrame *c = (AstFrame *) astCmpFrame( s, f, "", status );
      AstMapping *m = (AstMapping *) astUnitMap( 3, "", status );
      AstFrameSet *fs = astFrameSet( b, "", status );
      astAddFrame( fs, AST__BASE, m, c );
      astAddFrame( p, AST__CURRENT, m, fs );
      b = astAnnul( b ); s = astAnnul( s ); f = astAnnul( f ); c = astAnnul( c );
      m = astAnnul( m ); fs = astAnnul( fs );
   } else if( !strncmp( op, "remap_zoom:", 11 ) ) {
      /* A Frame remapped by a ZoomMap of factor 2. astRemapFrame makes the
         Frame current and then the current Frame current again through the
         vtab before remapping it, so the inner Plots are brought up to date
         with the Mapping not yet remapped. */
      int iframe = atoi( op + 11 );
      AstFrame *f = astGetFrame( p, iframe );
      AstMapping *m = (AstMapping *) astZoomMap( astGetNaxes( f ), 2.0, "", status );
      astRemapFrame( p, iframe, m );
      f = astAnnul( f ); m = astAnnul( m );
   } else if( !strcmp( op, "add_perm" ) ) {
      /* The current Frame's axes in the order 3, 1, 2, joined to it by a
         PermMap, so that the world axes that depend on two pixel axes are
         axes 2 and 3. Under astCLASS the permutations are zero-based. */
      int inperm[ 3 ] = { 1, 2, 0 };
      int outperm[ 3 ] = { 2, 0, 1 };
      AstFrame *f = astFrame( 3, "Domain=PERM", status );
      AstMapping *m = (AstMapping *) astPermMap( 3, inperm, 3, outperm, NULL, "", status );
      astAddFrame( p, AST__CURRENT, m, f );
      f = astAnnul( f ); m = astAnnul( m );
   } else if( !strncmp( op, "perm_axes:", 10 ) ) {
      /* The current Frame's axes permuted, given as one-based axes; under
         astCLASS astPermAxes takes them zero-based. */
      int perm[ 3 ];
      sscanf( op + 10, "%d,%d,%d", perm, perm + 1, perm + 2 );
      perm[ 0 ]--; perm[ 1 ]--; perm[ 2 ]--;
      astPermAxes( p, perm );
   } else if( !strncmp( op, "set_unit:", 9 ) ) {
      /* A Frame attribute set as a string, which restores the FrameSet's
         integrity by remapping the current Frame. */
      char attr[ 40 ];
      int axis;
      const char *unit = strchr( op + 9, ':' ) + 1;
      axis = atoi( op + 9 );
      snprintf( attr, sizeof( attr ), "Unit(%d)", axis );
      astSetC( p, attr, unit );
   } else if( !strncmp( op, "set_label:", 10 ) ) {
      /* Frame attributes of the current Frame, which plot3d.c's SetAttrib
         and ClearAttrib pass on to the parent class. */
      char attr[ 40 ];
      const char *label = strchr( op + 10, ':' ) + 1;
      snprintf( attr, sizeof( attr ), "Label(%d)", atoi( op + 10 ) );
      astSetC( p, attr, label );
   } else if( !strncmp( op, "clear_label:", 12 ) ) {
      char attr[ 40 ];
      snprintf( attr, sizeof( attr ), "Label(%d)", atoi( op + 12 ) );
      astClear( p, attr );
   } else if( !strncmp( op, "set_title:", 10 ) ) {
      astSetC( p, "Title", op + 10 );
   } else if( !strncmp( op, "set_digits:", 11 ) ) {
      astSetI( p, "Digits", atoi( op + 11 ) );
   } else if( !strncmp( op, "set_epoch_mjd:", 14 ) ) {
      char epoch[ 40 ];
      snprintf( epoch, sizeof( epoch ), "MJD %s", op + 14 );
      astSetC( p, "Epoch", epoch );
   } else if( !strcmp( op, "remove_frame:current" ) ) {
      astRemoveFrame( p, AST__CURRENT );
   } else if( !strncmp( op, "remove_frame:", 13 ) ) {
      astRemoveFrame( p, atoi( op + 13 ) );
   } else if( !strncmp( op, "find_frame:", 11 ) ) {
      /* A 3-D Frame with the Domain, which only the Frame of that Domain
         matches. */
      AstFrame *t = astFrame( 3, "Domain=%s", status, op + 11 );
      AstFrameSet *r = astFindFrame( p, t, op + 11 );
      if( !r ) { fprintf( stderr, "find_frame %s found nothing\n", op + 11 ); exit( 1 ); }
      r = astAnnul( r );
      t = astAnnul( t );
   } else {
      fprintf( stderr, "unknown change %s\n", op );
      exit( 1 );
   }
}

/* Apply a change's operations to a Plot3D, in turn. */
static void apply_change( AstPlot3D *p, const char *ops ) {
   char buf[ 200 ], *op, *next;
   snprintf( buf, sizeof( buf ), "%s", ops );
   for( op = buf; op; op = next ) {
      next = strchr( op, ';' );
      if( next ) *next++ = 0;
      apply_op( p, op );
   }
}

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
   printf( "                units: [" ); rstr( astGetUnit( cur, 0 ) );
   printf( ", " ); rstr( astGetUnit( cur, 1 ) ); printf( "],\n" );
   printf( "                title: " ); rstr( astGetTitle( cur ) );
   printf( ",\n                labels: [" ); rstr( astGetLabel( cur, 0 ) );
   printf( ", " ); rstr( astGetLabel( cur, 1 ) );
   printf( "],\n                digits: %d,\n                epoch: ", astGetDigits( cur ) );
   flit( astGetEpoch( cur ) ); printf( ",\n" );
   {
      double cx = 0.5*( plot->xlo + plot->xhi ), cy = 0.5*( plot->ylo + plot->yhi );
      double ox, oy;
      astTran2( plot, 1, &cx, &cy, 1, &ox, &oy );
      printf( "                centre: [" ); flit( ox ); printf( ", " ); flit( oy );
      printf( "],\n" );
   }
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

/* The dump of the test1 Plot3D with Tol=0.05 set, with the Tol card of
   each inner Plot taken out: every " Tol = " line but the first, which is
   the Plot part's. Exits if there are not three to take out. */
static char *copy_attr_dump( void ) {
   AstObject *obj = make_frame( "test1" );
   AstPlot3D *p = astPlot3D( obj, test1_g, test1_b, "", status );
   char *text, *out, *line, *next, *o;
   int seen = 0;
   astSet( p, "Tol=0.05", status );
   text = astToString( p );
   out = malloc( strlen( text ) + 1 );
   o = out;
   for( line = text; *line; line = next ) {
      next = strchr( line, '\n' );
      next = next ? next + 1 : line + strlen( line );
      if( !strncmp( line, " Tol = ", 7 ) && seen++ ) continue;
      memcpy( o, line, next - line );
      o += next - line;
   }
   *o = 0;
   if( seen != 4 ) {
      fprintf( stderr, "copy_attr: %d Tol cards, not 4\n", seen );
      exit( 1 );
   }
   text = astFree( text );
   p = astAnnul( p );
   obj = astAnnul( obj );
   return out;
}

static void print_tol( AstPlot *plot ) {
   if( astTestTol( plot ) ) {
      printf( "Some(" ); flit( astGetTol( plot ) ); printf( ")" );
   } else {
      printf( "None" );
   }
}

static const char *code_name( int code ) {
   if( code == AST__NAXIN ) return "Naxin";
   if( code == AST__3DFSET ) return "Threedfset";
   if( code == AST__BADBX ) return "Badbx";
   if( code == AST__PXFRRM ) return "Pxfrrm";
   if( code == AST__FRMIN ) return "Frmin";
   if( code == AST__INTER ) return "Inter";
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
           "    /// The Unit of each axis of the current Frame.\n"
           "    pub units: [&'static str; 2],\n"
           "    /// The Title, the Label of each axis, the Digits and the Epoch (an\n"
           "    /// MJD) of the current Frame.\n"
           "    pub title: &'static str,\n"
           "    pub labels: [&'static str; 2],\n"
           "    pub digits: i32,\n"
           "    pub epoch: f64,\n"
           "    /// The centre of the graphics box, transformed through the Plot.\n"
           "    pub centre: [f64; 2],\n"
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
           "/// A Plot3D built by the first construction case of `id`, then\n"
           "/// changed by `op`, and its state afterwards.\n"
           "pub struct Change {\n"
           "    pub id: &'static str,\n"
           "    pub op: &'static str,\n"
           "    pub state: Construct,\n"
           "}\n\n"
           "/// A change C refuses: its status and messages.\n"
           "pub struct ChangeRefusal {\n"
           "    pub id: &'static str,\n"
           "    pub op: &'static str,\n"
           "    pub code: &'static str,\n"
           "    pub messages: &'static [&'static str],\n"
           "}\n\n"
           "/// A Plot3D read from a C dump edited as `copy_attr_dump` in the\n"
           "/// probe edits it, and the Tol of its Plot part and of its XY, XZ\n"
           "/// and YZ Plots, `None` where it is unset.\n"
           "pub struct CopyAttr {\n"
           "    pub dump: &'static str,\n"
           "    pub part_tol: Option<f64>,\n"
           "    pub tol: [Option<f64>; 3],\n"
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
   {
      char *d = copy_attr_dump();
      AstPlot3D *p = (AstPlot3D *) astFromString( d );
      if( !astOK || !p ) { fprintf( stderr, "copy_attr: the dump did not load\n" ); return 1; }
      printf( "];\n\npub const COPY_ATTR: CopyAttr = CopyAttr {\n    dump: " );
      rstr( d );
      printf( ",\n    part_tol: " ); print_tol( (AstPlot *) p );
      printf( ",\n    tol: [" );
      print_tol( p->plotxy ); printf( ", " );
      print_tol( p->plotxz ); printf( ", " );
      print_tol( p->plotyz ); printf( "],\n};\n" );
      p = astAnnul( p );
      free( d );
   }
   printf( "\npub const CHANGE_CASES: &[Change] = &[\n" );
   for( i = 0; i < NCHANGE; i++ ) {
      const struct construct_case *c = change_base( changes[ i ].id );
      AstObject *obj = make_frame( c->id );
      AstPlot3D *p = astPlot3D( obj, c->g, c->b, "", status );
      nmsg = 0;
      apply_change( p, changes[ i ].op );
      if( !astOK ) {
         fprintf( stderr, "change %d (%s %s) failed: %s\n", i, c->id,
                  changes[ i ].op, nmsg ? msgs[ 0 ] : "" );
         return 1;
      }
      printf( "    Change {\n        id: " ); rstr( c->id );
      printf( ",\n        op: " ); rstr( changes[ i ].op ); printf( ",\n        state:\n" );
      print_construct( c, p );
      printf( "    },\n" );
      p = astAnnul( p );
      if( obj ) obj = astAnnul( obj );
   }
   printf( "];\n\npub const CHANGE_REFUSALS: &[ChangeRefusal] = &[\n" );
   for( i = 0; i < NCHANGEREF; i++ ) {
      const struct construct_case *c = change_base( change_refusals[ i ].id );
      AstObject *obj = make_frame( c->id );
      AstPlot3D *p = astPlot3D( obj, c->g, c->b, "", status );
      nmsg = 0;
      apply_change( p, change_refusals[ i ].op );
      if( astOK ) {
         fprintf( stderr, "change refusal %d (%s %s) was accepted\n", i, c->id,
                  change_refusals[ i ].op );
         return 1;
      }
      printf( "    ChangeRefusal {\n        id: " ); rstr( c->id );
      printf( ",\n        op: " ); rstr( change_refusals[ i ].op );
      printf( ",\n        code: \"%s\",\n        messages: &[", code_name( *status ) );
      astClearStatus;
      for( j = 0; j < nmsg; j++ ) { if( j ) printf( ", " ); rstr( msgs[ j ] ); }
      printf( "],\n    },\n" );
      p = astAnnul( p );
      if( obj ) obj = astAnnul( obj );
   }
   printf( "];\n" );
   return astOK ? 0 : 1;
}
