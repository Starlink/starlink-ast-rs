/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* plot3d_draw_probe -- draw on a Plot3D through the logging 3-D graphics
 * where the reference logs of fixtures/plot3d do not show what C does:
 * text at a position with no graphics coordinates, text and markers with a
 * zero Norm vector, markers whose every position is bad, a border on a
 * Plot3D whose current Frame is 2-D, the outline of a Region the Plot3D
 * cannot convert to, the border of the fixture rows (plot3d.c Text, Mark
 * and Border, plot.c RegionOutline), and the grid after an inner Plot's
 * Edge(1) is cleared (plot3d.c Grid, whose read of that Edge finds its
 * default by an invisible grid through the inner Plot's graphics). Each
 * case records the error status and every message reported, or none, and
 * the lines the logging graphics wrote.
 *
 * Every case starts from a fresh Plot3D over
 * programs/testplot3d/plot3d-test1.ast, built with the box of the fixture
 * rows. The positions a case draws at are printed with it, so the replay
 * draws at the same ones.
 *
 * The inner Plots are not reachable through the public interface, so the
 * probe is built as a class implementation is: astCLASS is defined and the
 * internal headers are included. The library is built with threads
 * (cmake's default), which changes the layout of every object, so
 * THREAD_SAFE is defined to match. The probe defines astPutErr itself to
 * collect the messages, so it does not link libast_err.
 *
 * Prints Rust source for crates/starlink-ast/tests/plot3d_draw_oracle/cases.rs.
 * Build in reference/starlink-ast/build (configured with
 * -DCMAKE_C_FLAGS=-ffp-contract=off) and run from
 * crates/starlink-ast/tests/fixtures, whose files it reads:
 *
 *   cc -ffp-contract=off -O3 -DHAVE_CONFIG_H -I. -Isrc -I../src -I.. \
 *      ../../../tools/oracle_fixtures/plot3d_draw_probe.c ../src/grf_log.c \
 *      -L. -last -last_pal -last_cminpack -last_grf3d_log -lm -Wl,-rpath,$PWD \
 *      -o ../../../tools/oracle_fixtures/plot3d_draw_probe
 *   cd ../../../crates/starlink-ast/tests/fixtures && \
 *      ../../../../tools/oracle_fixtures/plot3d_draw_probe \
 *      > ../plot3d_draw_oracle/cases.rs
 */
#define THREAD_SAFE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ast_err.h"
#define astCLASS plot3d_draw_probe
#include "object.h"
#include "channel.h"
#include "frame.h"
#include "frameset.h"
#include "permmap.h"
#include "box.h"
#include "wcsmap.h"
#include "plot.h"
#include "plot3d.h"
#include "grf3d_log.h"

static int status_value = 0;
static int *status = &status_value;

#define MAXMSG 8
static char msgs[ MAXMSG ][ 400 ];
static int nmsg = 0;

void astPutErr_( int status_value, const char *message ) {
   (void) status_value;
   if( !strncmp( message, "AST: Error", 10 ) ) return;
   if( nmsg < MAXMSG ) {
      snprintf( msgs[ nmsg ], sizeof( msgs[ nmsg ] ), "%s", message );
      nmsg++;
   }
}

/* The log, and how much of it has been printed. */
static FILE *logfile;
static long logpos = 0;

/* A Rust string literal, with control characters escaped. */
static void rs( const char *s ) {
   putchar( '"' );
   for( ; *s; s++ ) {
      unsigned char c = (unsigned char) *s;
      if( c == '"' || c == '\\' ) {
         putchar( '\\' );
         putchar( c );
      } else if( c < 0x20 || c == 0x7f ) {
         printf( "\\x%02x", c );
      } else {
         putchar( c );
      }
   }
   putchar( '"' );
}

static void flit( double value ) {
   char buf[ 40 ];
   if( value == AST__BAD ) { fputs( "BAD", stdout ); return; }
   snprintf( buf, sizeof( buf ), "%.17g", value );
   fputs( buf, stdout );
   if( !strpbrk( buf, ".en" ) ) fputs( ".0", stdout );
}

/* The Rust name of an error status. */
static const char *code_name( int code ) {
   switch( code ) {
      case AST__ATTIN: return "Attin";
      case AST__NAXIN: return "Naxin";
      case AST__NOCNV: return "Nocnv";
      case AST__GRFER: return "Grfer";
      case AST__3DFSET: return "Threedfset";
      default:
         fprintf( stderr, "status %d has no name in code_name\n", code );
         exit( 1 );
   }
}

static AstPlot3D *make_plot3d( void ) {
   static const float g[ 6 ] = { -1.0f, -1.0f, -1.0f, 1.0f, 1.0f, 1.0f };
   static const double b[ 6 ] = { 0.5, 0.5, 0.5, 155.5, 107.5, 1640.5 };
   AstChannel *ch = astChannel( NULL, NULL,
                                "SourceFile=programs/testplot3d/plot3d-test1.ast",
                                status );
   AstObject *fs = astRead( ch );
   AstPlot3D *p;
   ch = astAnnul( ch );
   if( !fs ) { fprintf( stderr, "cannot read plot3d-test1.ast\n" ); exit( 1 ); }
   p = astPlot3D( fs, g, b, " ", status );
   fs = astAnnul( fs );
   if( !astOK ) { fprintf( stderr, "cannot make the Plot3D\n" ); exit( 1 ); }
   return p;
}

/* The error reported since the last call, as the Rust field "field", and
   clear it. */
static void print_error( const char *field ) {
   int i;
   if( astOK ) {
      if( nmsg ) {
         fprintf( stderr, "messages without an error status\n" );
         exit( 1 );
      }
      printf( "        %s: None,\n", field );
   } else {
      printf( "        %s: Some((E::%s, &[", field, code_name( *status ) );
      for( i = 0; i < nmsg; i++ ) {
         if( i ) printf( ", " );
         rs( msgs[ i ] );
      }
      printf( "])),\n" );
      astClearStatus;
      nmsg = 0;
   }
}

/* Start a case, once its Plot3D is set up: its name, the positions it
   draws at, and the error the setting up reported, or none. */
static void begin_case( const char *name, int n, const double pos[][ 3 ] ) {
   int i, j;
   printf( "    Case {\n        name: " );
   rs( name );
   printf( ",\n        positions: &[" );
   for( i = 0; i < n; i++ ) {
      if( i ) printf( ", " );
      printf( "[" );
      for( j = 0; j < 3; j++ ) {
         if( j ) printf( ", " );
         flit( pos[ i ][ j ] );
      }
      printf( "]" );
   }
   printf( "],\n" );
   print_error( "setup" );
}

/* End a case: the error the drawing reported, or none, and the log lines
   written since the last case. */
static void end_case( void ) {
   int c;
   char line[ 100000 ];
   size_t len = 0;
   print_error( "error" );
   printf( "        log: &[\n" );
   fflush( logfile );
   fseek( logfile, logpos, SEEK_SET );
   while( ( c = fgetc( logfile ) ) != EOF ) {
      if( c == '\n' ) {
         line[ len ] = 0;
         printf( "            " );
         rs( line );
         printf( ",\n" );
         len = 0;
      } else if( len + 1 < sizeof( line ) ) {
         line[ len++ ] = (char) c;
      }
   }
   logpos = ftell( logfile );
   fseek( logfile, 0, SEEK_END );
   printf( "        ],\n    },\n" );
}

/* Draw markers at "n" positions. */
static void mark( AstPlot3D *p, int n, const double pos[][ 3 ] ) {
   double in[ 3 * 4 ];
   int i;
   for( i = 0; i < n; i++ ) {
      in[ i ] = pos[ i ][ 0 ];
      in[ 4 + i ] = pos[ i ][ 1 ];
      in[ 8 + i ] = pos[ i ][ 2 ];
   }
   astMark( p, n, 3, 4, in, 2 );
}

int main( void ) {
   AstPlot3D *p;
   static const float up[ 3 ] = { 0.0f, 0.0f, 1.0f };
   /* The position at the centre of the graphics box, and twice a position
      on the far side of the sky from it, which the projection of the cube
      gives no pixel position. */
   double centre[ 1 ][ 3 ];
   double farpos[ 2 ][ 3 ];
   logfile = tmpfile();
   astGrf3DLogInit( logfile );

   /* The centre of the graphics box in the current Frame of the Plot3D,
      and the antipode of its sky position. */
   p = make_plot3d();
   {
      double gin[ 3 ] = { 0.0, 0.0, 0.0 }, gout[ 3 ];
      astTranN( p, 1, 3, 1, gin, 1, 3, 1, gout );
      centre[ 0 ][ 0 ] = gout[ 0 ];
      centre[ 0 ][ 1 ] = gout[ 1 ];
      centre[ 0 ][ 2 ] = gout[ 2 ];
      farpos[ 0 ][ 0 ] = gout[ 0 ] + AST__DPI;
      farpos[ 0 ][ 1 ] = -gout[ 1 ];
      farpos[ 0 ][ 2 ] = gout[ 2 ];
      farpos[ 1 ][ 0 ] = farpos[ 0 ][ 0 ];
      farpos[ 1 ][ 1 ] = farpos[ 0 ][ 1 ];
      farpos[ 1 ][ 2 ] = farpos[ 0 ][ 2 ];
   }
   p = astAnnul( p );

   printf( "// Generated by tools/oracle_fixtures/plot3d_draw_probe.c\n"
           "// against the C library at the submodule pin. Do not edit.\n\n"
           "// Each value is printed with enough digits to read back exactly.\n"
           "#![allow(clippy::excessive_precision)]\n\n"
           "use starlink_ast::error::ErrorCode as E;\n\n"
           "/// A drawing on a fresh Plot3D over `plot3d-test1.ast`: the\n"
           "/// positions in its current Frame it draws at, the error C reported\n"
           "/// in setting it up and in drawing (each its status and every\n"
           "/// message), and the lines the logging graphics wrote.\n"
           "pub struct Case {\n"
           "    pub name: &'static str,\n"
           "    pub positions: &'static [[f64; 3]],\n"
           "    pub setup: Option<(E, &'static [&'static str])>,\n"
           "    pub error: Option<(E, &'static [&'static str])>,\n"
           "    pub log: &'static [&'static str],\n"
           "}\n\n"
           "pub const CASES: &[Case] = &[\n" );

   /* Text at a position with no graphics coordinates: nothing is drawn and
      no error is reported. */
   p = make_plot3d();
   begin_case( "text_bad_position", 1, farpos );
   astText( p, "Probe", farpos[ 0 ], up, "BL" );
   end_case();
   p = astAnnul( p );

   /* Text and markers with a zero Norm vector. */
   p = make_plot3d();
   astSet( p, "Norm(1)=0,Norm(2)=0,Norm(3)=0", status );
   begin_case( "text_zero_norm", 1, centre );
   astText( p, "Probe", centre[ 0 ], up, "BL" );
   end_case();
   p = astAnnul( p );

   p = make_plot3d();
   astSet( p, "Norm(1)=0,Norm(2)=0,Norm(3)=0", status );
   begin_case( "mark_zero_norm", 1, centre );
   mark( p, 1, centre );
   end_case();
   p = astAnnul( p );

   /* Markers whose every position is bad. */
   p = make_plot3d();
   begin_case( "mark_all_bad", 2, farpos );
   mark( p, 2, farpos );
   end_case();
   p = astAnnul( p );

   /* A border on a Plot3D whose current Frame is a 2-D Frame, added with a
      PermMap that keeps the first two axes. */
   p = make_plot3d();
   {
      static const int inperm[ 3 ] = { 1, 2, -1 };
      static const int outperm[ 2 ] = { 1, 2 };
      static const double constant[ 1 ] = { 1000.0 };
      AstPermMap *pm = astPermMap( 3, inperm, 2, outperm, constant, " ", status );
      AstFrame *f2 = astFrame( 2, "Domain=FLAT", status );
      astAddFrame( p, AST__CURRENT, pm, f2 );
      begin_case( "border_2d_current", 0, NULL );
      pm = astAnnul( pm );
      f2 = astAnnul( f2 );
   }
   astBorder( p );
   end_case();
   p = astAnnul( p );

   /* The outline of a Region in a Frame the Plot3D cannot convert to. */
   p = make_plot3d();
   {
      static const double lbnd[ 3 ] = { 0.0, 0.0, 0.0 };
      static const double ubnd[ 3 ] = { 1.0, 1.0, 1.0 };
      AstFrame *f3 = astFrame( 3, "Domain=NOWHERE", status );
      AstBox *box = astBox( f3, 1, lbnd, ubnd, NULL, " ", status );
      begin_case( "outline_no_conversion", 0, NULL );
      astRegionOutline( p, box );
      end_case();
      box = astAnnul( box );
      f3 = astAnnul( f3 );
   }
   p = astAnnul( p );

   /* The border of the fixture rows: three inner borders that meet no bad
      positions, then the three edges that meet at the corner opposite the
      root corner. */
   p = make_plot3d();
   begin_case( "border_edges", 0, NULL );
   astBorder( p );
   end_case();
   p = astAnnul( p );

   /* The grid after the XY Plot's Edge(1) is cleared, with no UpdatePlots
      to set it again: Grid reads that Edge as a string, which gives its
      default by an invisible grid of the XY Plot through its graphics. */
   p = make_plot3d();
   astClearEdge( p->plotxy, 0 );
   begin_case( "grid_after_clear_edge", 0, NULL );
   astGrid( p );
   end_case();
   p = astAnnul( p );

   printf( "];\n" );
   fclose( logfile );
   return astOK ? 0 : 1;
}
