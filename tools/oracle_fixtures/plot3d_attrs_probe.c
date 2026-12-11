/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* plot3d_attrs_probe -- set and clear a Plot3D's attributes as the C
 * library's attribute strings do (astSet and astClear, which reach plot3d.c
 * VSet and Clear, and so UpdatePlots, after each), and capture what the
 * Plot3D then reports and what each of its three inner Plots holds:
 *
 * - the Plot attributes plot3d.c forwards (its MAKE_ALL tables): the
 *   per-axis ones on axes 1, 2 and 3, the others, and the per-element styles
 *   on single elements and groups, through Element2D;
 * - the Plot attributes it does not forward (Edge, LabelAt, Centre,
 *   DrawTitle, TitleGap, TextGapType and Grf), kept to the Plot part;
 * - Norm and RootCorner, with, after each RootCorner, every inner Plot's
 *   Edge, NumLab, TextLab and LabelUnits and where it puts the corner of its
 *   graphics box (which ChangeRootCorner's mirroring moves);
 * - the errors of an axis out of range and of a zero Width or Size, through
 *   the protected accessors the typed Rust accessors mirror.
 *
 * Values are read through the protected accessors of plot.h and plot3d.h,
 * which give the stored value or the fixed default (the public string
 * interface gives, for Gap and the other attributes a Plot records while
 * drawing, the value a grid would use). The inner Plots are not reachable
 * through the public interface, so the probe is built as a class
 * implementation is: astCLASS is defined and the internal headers are
 * included. The library is built with threads (cmake's default), which
 * changes the layout of every object, so THREAD_SAFE is defined to match.
 * The probe defines astPutErr itself to collect the messages, so it does not
 * link libast_err.
 *
 * Prints Rust source for crates/starlink-ast/tests/plot3d_attrs_oracle/cases.rs.
 * Build in reference/starlink-ast/build (configured with
 * -DCMAKE_C_FLAGS=-ffp-contract=off) and run from
 * crates/starlink-ast/tests/fixtures, whose files it reads:
 *
 *   cc -ffp-contract=off -O3 -DHAVE_CONFIG_H -I. -Isrc -I../src -I.. \
 *      ../../../tools/oracle_fixtures/plot3d_attrs_probe.c ../src/grf_log.c \
 *      -L. -last -last_pal -last_cminpack -last_grf3d_log -lm -Wl,-rpath,$PWD \
 *      -o ../../../tools/oracle_fixtures/plot3d_attrs_probe
 *   cd ../../../crates/starlink-ast/tests/fixtures && \
 *      ../../../../tools/oracle_fixtures/plot3d_attrs_probe \
 *      > ../plot3d_attrs_oracle/cases.rs
 */
#define THREAD_SAFE
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ast_err.h"
#define astCLASS plot3d_attrs_probe
#include "object.h"
#include "channel.h"
#include "frame.h"
#include "frameset.h"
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
   snprintf( buf, sizeof( buf ), "%.17g", value );
   fputs( buf, stdout );
   if( !strpbrk( buf, ".en" ) ) fputs( ".0", stdout );
}

static void rstr( const char *s ) {
   putchar( '"' );
   for( ; *s; s++ ) {
      if( *s == '"' || *s == '\\' ) putchar( '\\' );
      putchar( *s );
   }
   putchar( '"' );
}

static void opt( int set, double value ) {
   if( set ) { fputs( "Some(", stdout ); flit( value ); fputs( ")", stdout ); }
   else fputs( "None", stdout );
}

static const char *code_name( int code ) {
   if( code == AST__AXIIN ) return "Axiin";
   if( code == AST__ATTIN ) return "Attin";
   if( code == AST__INTER ) return "Inter";
   if( code == AST__PLFMT ) return "Plfmt";
   if( code == AST__VSMAL ) return "Vsmal";
   if( code == AST__ZERAX ) return "Zerax";
   if( code == AST__GRFER ) return "Grfer";
   fprintf( stderr, "unexpected status %d\n", code );
   exit( 1 );
}

/* The error the last operation reported, if any, which it then clears. */
static void print_error( void ) {
   printf( "            error: " );
   if( astOK ) {
      printf( "None,\n" );
   } else {
      printf( "Some((\"%s\", ", code_name( *status ) );
      rstr( nmsg ? msgs[ 0 ] : "" );
      printf( ")),\n" );
      astClearStatus;
   }
   nmsg = 0;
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

/* The Plot3D a case id names: "test1", over plot3d-test1.ast as
   testplot3d.c builds it, or "null", over a default 3-D Frame. */
static AstPlot3D *make_plot3d( const char *id ) {
   if( !strcmp( id, "test1" ) ) {
      static const float g[ 6 ] = { -1.0f, -1.0f, -1.0f, 1.0f, 1.0f, 1.0f };
      static const double b[ 6 ] = { 0.5, 0.5, 0.5, 155.5, 107.5, 1640.5 };
      AstObject *fs = read_ast( "programs/testplot3d/plot3d-test1.ast" );
      AstPlot3D *p = astPlot3D( fs, g, b, "", status );
      fs = astAnnul( fs );
      return p;
   } else {
      static const float g[ 6 ] = { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f };
      static const double b[ 6 ] = { 0.0, 0.0, 0.0, 10.0, 20.0, 30.0 };
      return astPlot3D( NULL, g, b, "", status );
   }
}

static const char *ids[] = { "test1", "null" };
#define NID 2

static AstPlot *inner( AstPlot3D *p, int k ) {
   return k == 0 ? p->plotxy : ( k == 1 ? p->plotxz : p->plotyz );
}

/* Each inner Plot's Edge(1) and Edge(2), as C's codes (0 left, 1 top,
   2 right, 3 bottom), when set. */
static void print_edges( AstPlot3D *p ) {
   int k, ax;
   printf( "            edges: [" );
   for( k = 0; k < 3; k++ ) {
      AstPlot *pl = inner( p, k );
      printf( "%s[", k ? ", " : "" );
      for( ax = 0; ax < 2; ax++ ) {
         if( ax ) printf( ", " );
         opt( astTestEdge( pl, ax ), astGetEdge( pl, ax ) );
      }
      printf( "]" );
   }
   printf( "],\n" );
}

/* Per-axis attributes: the ones plot3d.c forwards, with its whichplots,
   then the ones it does not. */
enum { A_MinTick, A_Abbrev, A_Gap, A_LogGap, A_LogPlot, A_LogTicks, A_LogLabel,
       A_LabelUp, A_DrawAxes, A_LabelUnits, A_MinTickLen, A_MajTickLen,
       A_NumLab, A_NumLabGap, A_TextLab, A_TextLabGap, A_Edge, A_LabelAt,
       A_Centre, NAXATTR };
static const char *axnames[ NAXATTR ] = {
   "MinTick", "Abbrev", "Gap", "LogGap", "LogPlot", "LogTicks", "LogLabel",
   "LabelUp", "DrawAxes", "LabelUnits", "MinTickLen", "MajTickLen",
   "NumLab", "NumLabGap", "TextLab", "TextLabGap", "Edge", "LabelAt", "Centre" };

/* The value each is set to on (1-based) axis k; integers and flags are
   whole numbers. */
static double axval( int a, int k ) {
   switch( a ) {
   case A_MinTick: return 2 + k;
   case A_Abbrev: return 0;
   case A_Gap: return 0.01*k;
   case A_LogGap: return 10.0 + k;
   case A_LogPlot: return 1;
   case A_LogTicks: return 0;
   case A_LogLabel: return 1;
   case A_LabelUp: return 1;
   case A_DrawAxes: return 0;
   case A_LabelUnits: return 0;
   case A_MinTickLen: return 0.01*k;
   case A_MajTickLen: return 0.02*k;
   case A_NumLab: return 0;
   case A_NumLabGap: return 0.02*k;
   case A_TextLab: return 0;
   case A_TextLabGap: return 0.03*k;
   case A_Edge: return k == 2 ? 2 : 1;
   case A_LabelAt: return 0.5*k;
   case A_Centre: return 0.25*k;
   }
   return 0;
}

static int axint( int a ) {
   return a != A_Gap && a != A_LogGap && a != A_MinTickLen && a != A_MajTickLen
          && a != A_NumLabGap && a != A_TextLabGap && a != A_LabelAt && a != A_Centre;
}

#define AXDISPATCH(OP) \
   switch( a ) { \
   case A_MinTick: return OP(MinTick); case A_Abbrev: return OP(Abbrev); \
   case A_Gap: return OP(Gap); case A_LogGap: return OP(LogGap); \
   case A_LogPlot: return OP(LogPlot); case A_LogTicks: return OP(LogTicks); \
   case A_LogLabel: return OP(LogLabel); case A_LabelUp: return OP(LabelUp); \
   case A_DrawAxes: return OP(DrawAxes); case A_LabelUnits: return OP(LabelUnits); \
   case A_MinTickLen: return OP(MinTickLen); case A_MajTickLen: return OP(MajTickLen); \
   case A_NumLab: return OP(NumLab); case A_NumLabGap: return OP(NumLabGap); \
   case A_TextLab: return OP(TextLab); case A_TextLabGap: return OP(TextLabGap); \
   case A_Edge: return OP(Edge); case A_LabelAt: return OP(LabelAt); \
   case A_Centre: return OP(Centre); \
   } \
   return 0;

static double axget( AstPlot *p, int a, int axis ) {
#define G(n) (double) astGet##n( p, axis )
   AXDISPATCH(G)
#undef G
}
static int axtest( AstPlot *p, int a, int axis ) {
#define T(n) astTest##n( p, axis )
   AXDISPATCH(T)
#undef T
}
static int axset( AstPlot *p, int a, int axis, double v ) {
#define S(n) ( axint( a ) ? astSet##n( p, axis, (int) v ) : astSet##n( p, axis, v ), 0 )
   AXDISPATCH(S)
#undef S
}
static int axclear( AstPlot *p, int a, int axis ) {
#define C(n) ( astClear##n( p, axis ), 0 )
   AXDISPATCH(C)
#undef C
}

/* The values a per-axis attribute is set to on axes 1 to 3 of a Plot3D:
   axval's, except for Gap, which is twice the gap a grid of the Plot that
   labels the axis would use, so that the grids each update draws find
   curves to draw. */
static void axvalues( AstPlot3D *p, int a, double v[ 3 ] ) {
   int k;
   for( k = 1; k <= 3; k++ ) {
      v[ k - 1 ] = axval( a, k );
      if( a == A_Gap ) {
         AstPlot *pl = inner( p, p->axis_plot1[ k - 1 ] - 1 );
         char attr[ 20 ];
         snprintf( attr, sizeof( attr ), "Gap(%d)", p->axis_index1[ k - 1 ] + 1 );
         v[ k - 1 ] = 2.0*astGetD( pl, attr );
      }
   }
}

/* Set or clear a per-axis attribute through the attribute strings. */
static void axis_string_op( AstPlot3D *p, int a, int set, int k, const double v[ 3 ] ) {
   char buf[ 100 ];
   if( !set ) {
      snprintf( buf, sizeof( buf ), "%s(%d)", axnames[ a ], k );
      astClear( p, buf );
   } else if( a == A_Edge ) {
      static const char *edge[ 4 ] = { "left", "top", "right", "bottom" };
      snprintf( buf, sizeof( buf ), "%s(%d)=%s", axnames[ a ], k,
                edge[ (int) v[ k - 1 ] ] );
      astSet( p, "%s", status, buf );
   } else if( axint( a ) ) {
      snprintf( buf, sizeof( buf ), "%s(%d)=%d", axnames[ a ], k, (int) v[ k - 1 ] );
      astSet( p, "%s", status, buf );
   } else {
      snprintf( buf, sizeof( buf ), "%s(%d)=%.17g", axnames[ a ], k, v[ k - 1 ] );
      astSet( p, "%s", status, buf );
   }
}

static void print_axis_state( AstPlot3D *p, int a, const char *op ) {
   AstPlot *pp = (AstPlot *) p;
   int k, ax;
   printf( "        AxisState {\n            op: " ); rstr( op ); printf( ",\n" );
   print_error();
   printf( "            get: [" );
   for( ax = 0; ax < 3; ax++ ) { if( ax ) printf( ", " ); flit( axget( pp, a, ax ) ); }
   printf( "],\n            test: [" );
   for( ax = 0; ax < 3; ax++ ) {
      printf( "%s%s", ax ? ", " : "", axtest( pp, a, ax ) ? "true" : "false" );
   }
   printf( "],\n            planes: [" );
   for( k = 0; k < 3; k++ ) {
      AstPlot *pl = inner( p, k );
      printf( "%s[", k ? ", " : "" );
      for( ax = 0; ax < 2; ax++ ) {
         if( ax ) printf( ", " );
         opt( axtest( pl, a, ax ), axget( pl, a, ax ) );
      }
      printf( "]" );
   }
   printf( "],\n" );
   print_edges( p );
   printf( "        },\n" );
   if( !astOK ) { fprintf( stderr, "reading %s failed\n", axnames[ a ] ); exit( 1 ); }
}

/* Each per-axis attribute set on axes 1, 2 and 3 in turn, then cleared on
   axes 2, 1 and 3, on a fresh Plot3D. */
static void axis_cases( void ) {
   static const int ops[ 6 ][ 2 ] = { { 1, 1 }, { 1, 2 }, { 1, 3 }, { 0, 2 }, { 0, 1 }, { 0, 3 } };
   int i, a, j;
   printf( "pub const AXIS_CASES: &[AxisCase] = &[\n" );
   for( i = 0; i < NID; i++ ) {
      for( a = 0; a < NAXATTR; a++ ) {
         AstPlot3D *p = make_plot3d( ids[ i ] );
         double v[ 3 ];
         axvalues( p, a, v );
         printf( "    AxisCase {\n        p3d: " ); rstr( ids[ i ] );
         printf( ",\n        attr: " ); rstr( axnames[ a ] );
         printf( ",\n        value: [" );
         for( j = 0; j < 3; j++ ) { if( j ) printf( ", " ); flit( v[ j ] ); }
         printf( "],\n        states: &[\n" );
         for( j = 0; j < 6; j++ ) {
            char op[ 20 ];
            snprintf( op, sizeof( op ), "%s:%d", ops[ j ][ 0 ] ? "set" : "clear", ops[ j ][ 1 ] );
            nmsg = 0;
            axis_string_op( p, a, ops[ j ][ 0 ], ops[ j ][ 1 ], v );
            print_axis_state( p, a, op );
         }
         printf( "    ]},\n" );
         p = astAnnul( p );
      }
   }
   printf( "];\n\n" );
}

/* Attributes that are not per-axis or per-element: those plot3d.c
   forwards to all three Plots, then those it does not. */
enum { S_Tol, S_Invisible, S_TickAll, S_ForceExterior, S_Border, S_Clip, S_ClipOp,
       S_Escape, S_Grid, S_Labelling, S_DrawTitle, S_TitleGap, S_TextGapType,
       S_Grf, NSCATTR };
static const char *scnames[ NSCATTR ] = {
   "Tol", "Invisible", "TickAll", "ForceExterior", "Border", "Clip", "ClipOp",
   "Escape", "Grid", "Labelling", "DrawTitle", "TitleGap", "TextGapType", "Grf" };
static const char *scset[ NSCATTR ] = {
   "Tol=0.05", "Invisible=1", "TickAll=0", "ForceExterior=1", "Border=0", "Clip=3",
   "ClipOp=1", "Escape=0", "Grid=1", "Labelling=interior", "DrawTitle=1",
   "TitleGap=0.1", "TextGapType=plot", "Grf=0" };

#define SCDISPATCH(OP) \
   switch( a ) { \
   case S_Tol: return OP(Tol); case S_Invisible: return OP(Invisible); \
   case S_TickAll: return OP(TickAll); case S_ForceExterior: return OP(ForceExterior); \
   case S_Border: return OP(Border); case S_Clip: return OP(Clip); \
   case S_ClipOp: return OP(ClipOp); case S_Escape: return OP(Escape); \
   case S_Grid: return OP(Grid); case S_Labelling: return OP(Labelling); \
   case S_DrawTitle: return OP(DrawTitle); case S_TitleGap: return OP(TitleGap); \
   case S_TextGapType: return OP(TextGapType); case S_Grf: return OP(Grf); \
   } \
   return 0;

static double scget( AstPlot *p, int a ) {
#define G(n) (double) astGet##n( p )
   SCDISPATCH(G)
#undef G
}
static int sctest( AstPlot *p, int a ) {
#define T(n) astTest##n( p )
   SCDISPATCH(T)
#undef T
}

static void print_scalar_state( AstPlot3D *p, int a, const char *op ) {
   AstPlot *pp = (AstPlot *) p;
   int k;
   printf( "        ScalarState {\n            op: " ); rstr( op ); printf( ",\n" );
   print_error();
   printf( "            get: " ); flit( scget( pp, a ) );
   printf( ",\n            test: %s,\n            planes: [",
           sctest( pp, a ) ? "true" : "false" );
   for( k = 0; k < 3; k++ ) {
      AstPlot *pl = inner( p, k );
      if( k ) printf( ", " );
      opt( sctest( pl, a ), scget( pl, a ) );
   }
   printf( "],\n" );
   print_edges( p );
   printf( "        },\n" );
   if( !astOK ) { fprintf( stderr, "reading %s failed\n", scnames[ a ] ); exit( 1 ); }
}

static void scalar_cases( void ) {
   int i, a;
   printf( "pub const SCALAR_CASES: &[ScalarCase] = &[\n" );
   for( i = 0; i < NID; i++ ) {
      for( a = 0; a < NSCATTR; a++ ) {
         AstPlot3D *p = make_plot3d( ids[ i ] );
         printf( "    ScalarCase {\n        p3d: " ); rstr( ids[ i ] );
         printf( ",\n        attr: " ); rstr( scnames[ a ] );
         printf( ",\n        setting: " ); rstr( scset[ a ] );
         printf( ",\n        states: &[\n" );
         nmsg = 0;
         astSet( p, "%s", status, scset[ a ] );
         print_scalar_state( p, a, "set" );
         astClear( p, scnames[ a ] );
         print_scalar_state( p, a, "clear" );
         printf( "    ]},\n" );
         p = astAnnul( p );
      }
   }
   printf( "];\n\n" );
}

/* Element styles. */
enum { E_Style, E_Font, E_Colour, E_Width, E_Size, NSTYLE };
static const char *stnames[ NSTYLE ] = { "Style", "Font", "Colour", "Width", "Size" };

#define STDISPATCH(OP) \
   switch( a ) { \
   case E_Style: return OP(Style); case E_Font: return OP(Font); \
   case E_Colour: return OP(Colour); case E_Width: return OP(Width); \
   case E_Size: return OP(Size); \
   } \
   return 0;

static double stget( AstPlot *p, int a, int id ) {
#define G(n) (double) astGet##n( p, id )
   STDISPATCH(G)
#undef G
}
static int sttest( AstPlot *p, int a, int id ) {
#define T(n) astTest##n( p, id )
   STDISPATCH(T)
#undef T
}

/* The operations on each style, as (set or clear, element name, value
   index). */
struct style_op { int set; const char *element; };
static const struct style_op style_ops[] = {
   { 1, "Border" }, { 1, "Axis3" }, { 1, "NumLab2" }, { 1, "TextLab1" },
   { 1, "Ticks3" }, { 1, "Grid1" }, { 1, "Axes" }, { 0, "Axis1" }, { 0, "Ticks" },
};
#define NSTYLEOP ( (int)( sizeof( style_ops ) / sizeof( style_ops[ 0 ] ) ) )

static void print_style_state( AstPlot3D *p, int a, const char *op ) {
   AstPlot *pp = (AstPlot *) p;
   int k, id;
   printf( "        StyleState {\n            op: " ); rstr( op ); printf( ",\n" );
   print_error();
   printf( "            get: [" );
   for( id = 0; id < AST__NPID; id++ ) { if( id ) printf( ", " ); flit( stget( pp, a, id ) ); }
   printf( "],\n            test: [" );
   for( id = 0; id < AST__NPID; id++ ) {
      printf( "%s%s", id ? ", " : "", sttest( pp, a, id ) ? "true" : "false" );
   }
   printf( "],\n            planes: [\n" );
   for( k = 0; k < 3; k++ ) {
      AstPlot *pl = inner( p, k );
      printf( "                [" );
      for( id = 0; id < AST__NPID; id++ ) {
         if( id ) printf( ", " );
         opt( sttest( pl, a, id ), stget( pl, a, id ) );
      }
      printf( "],\n" );
   }
   printf( "            ],\n        },\n" );
   if( !astOK ) { fprintf( stderr, "reading %s failed\n", stnames[ a ] ); exit( 1 ); }
}

static void style_cases( void ) {
   int i, a, j;
   printf( "pub const STYLE_CASES: &[StyleCase] = &[\n" );
   for( i = 0; i < NID; i++ ) {
      for( a = 0; a < NSTYLE; a++ ) {
         AstPlot3D *p = make_plot3d( ids[ i ] );
         printf( "    StyleCase {\n        p3d: " ); rstr( ids[ i ] );
         printf( ",\n        attr: " ); rstr( stnames[ a ] );
         printf( ",\n        states: &[\n" );
         for( j = 0; j < NSTYLEOP; j++ ) {
            char buf[ 100 ], op[ 60 ];
            double v = ( a >= E_Width ) ? 1.5 + 0.5*j : 2 + j;
            nmsg = 0;
            if( style_ops[ j ].set ) {
               if( a >= E_Width ) {
                  snprintf( buf, sizeof( buf ), "%s(%s)=%.17g", stnames[ a ],
                            style_ops[ j ].element, v );
               } else {
                  snprintf( buf, sizeof( buf ), "%s(%s)=%d", stnames[ a ],
                            style_ops[ j ].element, (int) v );
               }
               astSet( p, "%s", status, buf );
               snprintf( op, sizeof( op ), "set:%s:%.17g", style_ops[ j ].element, v );
            } else {
               snprintf( buf, sizeof( buf ), "%s(%s)", stnames[ a ], style_ops[ j ].element );
               astClear( p, buf );
               snprintf( op, sizeof( op ), "clear:%s", style_ops[ j ].element );
            }
            print_style_state( p, a, op );
         }
         printf( "    ]},\n" );
         p = astAnnul( p );
      }
   }
   printf( "];\n\n" );
}

/* RootCorner and the inner Plots' state ChangeRootCorner sets. */
static void print_corner_state( AstPlot3D *p, const char *op ) {
   int k, ax;
   printf( "        CornerState {\n            op: " ); rstr( op ); printf( ",\n" );
   print_error();
   printf( "            get: " ); rstr( astGetC( p, "RootCorner" ) );
   printf( ",\n            test: %s,\n", astTestRootCorner( p ) ? "true" : "false" );
   print_edges( p );
#define FLAGS(field,n) \
   printf( "            " field ": [" ); \
   for( k = 0; k < 3; k++ ) { \
      AstPlot *pl = inner( p, k ); \
      printf( "%s[", k ? ", " : "" ); \
      for( ax = 0; ax < 2; ax++ ) { \
         if( ax ) printf( ", " ); \
         opt( astTest##n( pl, ax ), astGet##n( pl, ax ) ); \
      } \
      printf( "]" ); \
   } \
   printf( "],\n" );
   FLAGS("num_lab",NumLab)
   FLAGS("text_lab",TextLab)
   FLAGS("label_units",LabelUnits)
#undef FLAGS
   printf( "            corner: [" );
   for( k = 0; k < 3; k++ ) {
      AstPlot *pl = inner( p, k );
      double x = pl->xlo, y = pl->ylo, ox, oy;
      astTran2( pl, 1, &x, &y, 1, &ox, &oy );
      printf( "%s[", k ? ", " : "" ); flit( ox ); printf( ", " ); flit( oy ); printf( "]" );
   }
   printf( "],\n        },\n" );
   if( !astOK ) { fprintf( stderr, "reading RootCorner failed\n" ); exit( 1 ); }
}

static const char *corner_seqs[] = {
   "set:LLL;clear", "set:ULL;clear", "set:LUL;clear", "set:UUL;clear",
   "set:LLU;clear", "set:ULU;clear", "set:LUU;clear", "set:UUU;clear",
   "set:ULU;set:LUL;clear", "set:uul",
};
#define NCORNERSEQ ( (int)( sizeof( corner_seqs ) / sizeof( corner_seqs[ 0 ] ) ) )

static void corner_cases( void ) {
   int i, j;
   printf( "pub const CORNER_CASES: &[CornerCase] = &[\n" );
   for( i = 0; i < NID; i++ ) {
      for( j = 0; j < NCORNERSEQ; j++ ) {
         char buf[ 100 ], *op, *next;
         AstPlot3D *p = make_plot3d( ids[ i ] );
         printf( "    CornerCase {\n        p3d: " ); rstr( ids[ i ] );
         printf( ",\n        states: &[\n" );
         nmsg = 0;
         print_corner_state( p, "new" );
         snprintf( buf, sizeof( buf ), "%s", corner_seqs[ j ] );
         for( op = buf; op; op = next ) {
            next = strchr( op, ';' );
            if( next ) *next++ = 0;
            if( !strncmp( op, "set:", 4 ) ) {
               astSet( p, "RootCorner=%s", status, op + 4 );
            } else {
               astClear( p, "RootCorner" );
            }
            print_corner_state( p, op );
         }
         printf( "    ]},\n" );
         p = astAnnul( p );
      }
   }
   printf( "];\n\n" );
}

/* Norm. */
static void print_norm_state( AstPlot3D *p, const char *op ) {
   int ax;
   printf( "        NormState {\n            op: " ); rstr( op ); printf( ",\n" );
   print_error();
   printf( "            get: [" );
   for( ax = 0; ax < 3; ax++ ) { if( ax ) printf( ", " ); flit( astGetNorm( p, ax ) ); }
   printf( "],\n            test: [" );
   for( ax = 0; ax < 3; ax++ ) {
      printf( "%s%s", ax ? ", " : "", astTestNorm( p, ax ) ? "true" : "false" );
   }
   printf( "],\n" );
   print_edges( p );
   printf( "        },\n" );
}

static void norm_cases( void ) {
   static const char *ops[] = { "set:1:2.5", "set:2:0.5", "set:3:4", "set:1:BAD",
                                "clear:2", "clear:3" };
   int i, j;
   printf( "pub const NORM_CASES: &[NormCase] = &[\n" );
   for( i = 0; i < NID; i++ ) {
      AstPlot3D *p = make_plot3d( ids[ i ] );
      printf( "    NormCase {\n        p3d: " ); rstr( ids[ i ] );
      printf( ",\n        states: &[\n" );
      nmsg = 0;
      print_norm_state( p, "new" );
      for( j = 0; j < (int)( sizeof( ops ) / sizeof( ops[ 0 ] ) ); j++ ) {
         int axis = ops[ j ][ strlen( ops[ j ] ) > 5 && ops[ j ][ 0 ] == 's' ? 4 : 6 ] - '0';
         if( ops[ j ][ 0 ] == 's' ) {
            const char *v = ops[ j ] + 6;
            if( !strcmp( v, "BAD" ) ) {
               astSet( p, "Norm(%d)=%.17g", status, axis, AST__BAD );
            } else {
               astSet( p, "Norm(%d)=%s", status, axis, v );
            }
         } else {
            char buf[ 20 ];
            snprintf( buf, sizeof( buf ), "Norm(%d)", axis );
            astClear( p, buf );
         }
         print_norm_state( p, ops[ j ] );
      }
      printf( "    ]},\n" );
      p = astAnnul( p );
   }
   printf( "];\n\n" );
}

/* Errors, each through the protected accessor on a fresh Plot3D. */
static void print_error_case( const char *op ) {
   printf( "    ErrorCase {\n        op: " ); rstr( op ); printf( ",\n" );
   if( astOK ) { fprintf( stderr, "%s did not fail\n", op ); exit( 1 ); }
   printf( "        code: \"%s\",\n        message: ", code_name( *status ) );
   rstr( nmsg ? msgs[ 0 ] : "" );
   printf( ",\n    },\n" );
   astClearStatus;
   nmsg = 0;
}

static void error_cases( void ) {
   static const char *ops[] = { "get", "test", "set", "clear" };
   AstPlot3D *p = make_plot3d( "test1" );
   char op[ 60 ];
   int a, j;
   printf( "pub const ERROR_CASES: &[ErrorCase] = &[\n" );
   for( a = 0; a < NAXATTR; a++ ) {
      for( j = 0; j < 4; j++ ) {
         nmsg = 0;
         if( j == 0 ) axget( (AstPlot *) p, a, 3 );
         else if( j == 1 ) axtest( (AstPlot *) p, a, 3 );
         else if( j == 2 ) axset( (AstPlot *) p, a, 3, axval( a, 1 ) );
         else axclear( (AstPlot *) p, a, 3 );
         snprintf( op, sizeof( op ), "%s:%s:4", ops[ j ], axnames[ a ] );
         print_error_case( op );
      }
   }
   nmsg = 0; astSetLogPlot( p, 2, 1 ); print_error_case( "set:LogPlot:3" );
   nmsg = 0; astClearLogPlot( p, 2 ); print_error_case( "clear:LogPlot:3" );
   nmsg = 0; astGetNorm( p, 3 ); print_error_case( "get:Norm:4" );
   nmsg = 0; astTestNorm( p, 3 ); print_error_case( "test:Norm:4" );
   nmsg = 0; astSetNorm( p, 3, 2.0 ); print_error_case( "set:Norm:4" );
   nmsg = 0; astClearNorm( p, 3 ); print_error_case( "clear:Norm:4" );
   nmsg = 0; astSetNorm( p, -1, 2.0 ); print_error_case( "set:Norm:0" );
   nmsg = 0; astSetWidth( p, AST__AXIS1_ID, 0.0 ); print_error_case( "set:Width:Axis1:0" );
   nmsg = 0; astSetSize( p, AST__BORDER_ID, 0.0 ); print_error_case( "set:Size:Border:0" );
   /* An unusable RootCorner after another setting, whose message C prints
      from the NUL that ended that setting (c-library-quirks.md); first in
      the string, C would print from the byte before its buffer. */
   nmsg = 0; astSet( p, "Norm(1)=2,RootCorner=XYZ", status );
   print_error_case( "set:RootCorner:after:XYZ" );
   printf( "];\n" );
   p = astAnnul( p );
}

int main( void ) {
   astWatch( status );

   printf( "// Generated by tools/oracle_fixtures/plot3d_attrs_probe.c.\n"
           "// Do not edit.\n\n"
           "#![allow(clippy::excessive_precision, clippy::approx_constant)]\n\n"
           "/// The bad value, `AST__BAD`.\n"
           "pub const BAD: f64 = -f64::MAX;\n\n"
           "/// A per-axis Plot attribute set on axes 1, 2 and 3 of a fresh Plot3D\n"
           "/// (`p3d`, \"test1\" or \"null\") to `value`, then cleared, with the state\n"
           "/// after each operation. Flags and integers are whole numbers; an Edge\n"
           "/// is C's code, 0 left, 1 top, 2 right, 3 bottom.\n"
           "pub struct AxisCase {\n"
           "    pub p3d: &'static str,\n"
           "    pub attr: &'static str,\n"
           "    pub value: [f64; 3],\n"
           "    pub states: &'static [AxisState],\n"
           "}\n\n"
           "pub struct AxisState {\n"
           "    /// \"set:k\" or \"clear:k\".\n"
           "    pub op: &'static str,\n"
           "    /// The status, as an `ErrorCode` variant name, and first message.\n"
           "    pub error: Option<(&'static str, &'static str)>,\n"
           "    /// The Plot3D's value and whether it is set, on axes 1 to 3.\n"
           "    pub get: [f64; 3],\n"
           "    pub test: [bool; 3],\n"
           "    /// The XY, XZ and YZ Plots' values on axes 1 and 2, when set.\n"
           "    pub planes: [[Option<f64>; 2]; 3],\n"
           "    /// The XY, XZ and YZ Plots' Edge(1) and Edge(2), when set.\n"
           "    pub edges: [[Option<f64>; 2]; 3],\n"
           "}\n\n"
           "/// An attribute that is not per-axis or per-element set with\n"
           "/// `setting` on a fresh Plot3D, then cleared.\n"
           "pub struct ScalarCase {\n"
           "    pub p3d: &'static str,\n"
           "    pub attr: &'static str,\n"
           "    pub setting: &'static str,\n"
           "    pub states: &'static [ScalarState],\n"
           "}\n\n"
           "pub struct ScalarState {\n"
           "    pub op: &'static str,\n"
           "    pub error: Option<(&'static str, &'static str)>,\n"
           "    pub get: f64,\n"
           "    pub test: bool,\n"
           "    pub planes: [Option<f64>; 3],\n"
           "    pub edges: [[Option<f64>; 2]; 3],\n"
           "}\n\n"
           "/// An element style set and cleared on elements and groups of a\n"
           "/// fresh Plot3D in turn.\n"
           "pub struct StyleCase {\n"
           "    pub p3d: &'static str,\n"
           "    pub attr: &'static str,\n"
           "    pub states: &'static [StyleState],\n"
           "}\n\n"
           "pub struct StyleState {\n"
           "    /// \"set:element:value\" or \"clear:element\".\n"
           "    pub op: &'static str,\n"
           "    pub error: Option<(&'static str, &'static str)>,\n"
           "    /// The Plot3D's value and whether it is set, per single element.\n"
           "    pub get: [f64; 20],\n"
           "    pub test: [bool; 20],\n"
           "    /// The XY, XZ and YZ Plots' values per single element, when set.\n"
           "    pub planes: [[Option<f64>; 20]; 3],\n"
           "}\n\n"
           "/// RootCorner set and cleared on a fresh Plot3D, with the state\n"
           "/// first and after each operation.\n"
           "pub struct CornerCase {\n"
           "    pub p3d: &'static str,\n"
           "    pub states: &'static [CornerState],\n"
           "}\n\n"
           "pub struct CornerState {\n"
           "    /// \"new\", \"set:corner\" or \"clear\".\n"
           "    pub op: &'static str,\n"
           "    pub error: Option<(&'static str, &'static str)>,\n"
           "    pub get: &'static str,\n"
           "    pub test: bool,\n"
           "    pub edges: [[Option<f64>; 2]; 3],\n"
           "    pub num_lab: [[Option<f64>; 2]; 3],\n"
           "    pub text_lab: [[Option<f64>; 2]; 3],\n"
           "    pub label_units: [[Option<f64>; 2]; 3],\n"
           "    /// The lower-left corner of each Plot's graphics box, transformed\n"
           "    /// through the Plot.\n"
           "    pub corner: [[f64; 2]; 3],\n"
           "}\n\n"
           "/// Norm set and cleared on a fresh Plot3D.\n"
           "pub struct NormCase {\n"
           "    pub p3d: &'static str,\n"
           "    pub states: &'static [NormState],\n"
           "}\n\n"
           "pub struct NormState {\n"
           "    /// \"new\", \"set:axis:value\" or \"clear:axis\".\n"
           "    pub op: &'static str,\n"
           "    pub error: Option<(&'static str, &'static str)>,\n"
           "    pub get: [f64; 3],\n"
           "    pub test: [bool; 3],\n"
           "    pub edges: [[Option<f64>; 2]; 3],\n"
           "}\n\n"
           "/// An accessor called with an unusable argument on the \"test1\"\n"
           "/// Plot3D: \"get:Gap:4\" and the like, with C's status and first message.\n"
           "pub struct ErrorCase {\n"
           "    pub op: &'static str,\n"
           "    pub code: &'static str,\n"
           "    pub message: &'static str,\n"
           "}\n\n" );

   axis_cases();
   scalar_cases();
   style_cases();
   corner_cases();
   norm_cases();
   error_cases();
   return astOK ? 0 : 1;
}
