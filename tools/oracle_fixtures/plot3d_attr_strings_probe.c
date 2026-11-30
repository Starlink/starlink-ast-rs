/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* plot3d_attr_strings_probe -- apply attribute strings to Plot3Ds with
 * astSet, astSetC, astGetC, astTest and astClear, and capture what the C
 * library does with each: the value or flag returned, or the error status
 * and every message reported, with the Native dump of the Plot3D after each
 * case.
 *
 * The cases cover the names plot3d.c handles itself (Norm, Norm(axis) and
 * RootCorner), the plane suffixes (_XY, _YX, _XZ, _ZX, _YZ and _ZY, in any
 * case) that pass a name to one inner Plot, the names it passes to the Plot
 * class, and the over-long names of testcorruptinput.c's test_attributes.
 * After an operation that names a plane, the probe also asks each inner Plot
 * itself (astTest or astGetC on the Plot), which shows the Plot the suffix
 * reached; the inner Plots are not reachable through the public interface,
 * so the probe is built as a class implementation is: astCLASS is defined
 * and the internal headers are included, with THREAD_SAFE to match the
 * library's object layout.
 *
 * A get of an attribute whose value comes from a grid the Plot draws (Gap,
 * Grid, Labelling and the others plot.c finds with its GetUsed functions) is
 * answered by C through an invisible grid of the Plot3D or of an inner Plot,
 * drawn through the logging 3-D graphics, which is linked with no log open.
 *
 * The probe defines astPutErr itself to collect the messages, so it does not
 * link libast_err.
 *
 * Prints Rust source for
 * crates/starlink-ast/tests/plot3d_attr_strings_oracle/cases.rs. Build in
 * reference/starlink-ast/build (configured with -DCMAKE_C_FLAGS=-ffp-contract=off)
 * and run from crates/starlink-ast/tests/fixtures, whose files it reads:
 *
 *   cc -ffp-contract=off -O3 -DHAVE_CONFIG_H -I. -Isrc -I../src -I.. \
 *      ../../../tools/oracle_fixtures/plot3d_attr_strings_probe.c ../src/grf_log.c \
 *      -L. -last -last_pal -last_cminpack -last_grf3d_log -lm -Wl,-rpath,$PWD \
 *      -o ../../../tools/oracle_fixtures/plot3d_attr_strings_probe
 *   cd ../../../crates/starlink-ast/tests/fixtures && \
 *      ../../../../tools/oracle_fixtures/plot3d_attr_strings_probe \
 *      > ../plot3d_attr_strings_oracle/cases.rs
 */
#define THREAD_SAFE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ast_err.h"
#define astCLASS plot3d_attr_strings_probe
#include "memory.h"
#include "object.h"
#include "channel.h"
#include "frame.h"
#include "frameset.h"
#include "plot.h"
#include "plot3d.h"

static int status_value = 0;
static int *status = &status_value;

/* The messages reported since the last operation. */
#define MAXMSG 16
static char msgs[ MAXMSG ][ 1024 ];
static int nmsg = 0;

void astPutErr_( int status_value, const char *message ) {
   (void) status_value;
   if( !strncmp( message, "AST: Error", 10 ) ) return;
   if( nmsg < MAXMSG ) {
      snprintf( msgs[ nmsg ], sizeof( msgs[ nmsg ] ), "%s", message );
      nmsg++;
   }
}

enum { OP_END, OP_SET, OP_SETC, OP_GET, OP_TEST, OP_CLEAR, OP_PGET, OP_PTEST };

/* An operation: for OP_PGET and OP_PTEST, "plane" is the inner Plot asked
   (0 for XY, 1 for XZ, 2 for YZ). */
struct op { int kind; const char *a; const char *b; int plane; };

#define SET( s ) { OP_SET, s, NULL, 0 }
#define SETC( n, v ) { OP_SETC, n, v, 0 }
#define GET( n ) { OP_GET, n, NULL, 0 }
#define TEST( n ) { OP_TEST, n, NULL, 0 }
#define CLEAR( n ) { OP_CLEAR, n, NULL, 0 }
#define PGET( k, n ) { OP_PGET, n, NULL, k }
#define PTEST( k, n ) { OP_PTEST, n, NULL, k }
/* The value and set state of an attribute. */
#define SEE( n ) GET( n ), TEST( n )
/* Whether each inner Plot has an attribute set. */
#define PTESTS( n ) PTEST( 0, n ), PTEST( 1, n ), PTEST( 2, n )

#define MAXOP 200
struct acase {
   const char *name;
   const char *object;
   struct op ops[ MAXOP ];
};

/* A name of 300 "x"s and a suffix, as testcorruptinput.c builds them. */
static char long_index[ 310 ];
static char long_index_set[ 310 ];
static char long_plane[ 310 ];
static char long_plane_set[ 310 ];
#define LONG_SPEC "colour_xyzxyzxyzxyzxyzxyzxyzxyzxyzxyz"

static const struct acase cases[] = {

/* Norm and Norm(axis): set only with an index, tested and cleared with or
   without one. */
   { "norm", "null", {
      SEE( "Norm(1)" ), TEST( "Norm" ),
      SET( "Norm(2)=0.5" ), SEE( "Norm(2)" ), TEST( "Norm" ),
      SET( "Norm(1)=2,Norm(3)=0" ), SEE( "Norm(1)" ), SEE( "Norm(3)" ),
      SET( "norm( 1 )=3" ), SET( "Norm(1)= 4 " ), GET( "Norm(1)" ),
      CLEAR( "Norm(1)" ), SEE( "Norm(1)" ), TEST( "Norm" ),
      CLEAR( "Norm" ), TEST( "Norm" ), SEE( "Norm(2)" ),
      SET( "Norm(4)=1" ), GET( "Norm(4)" ), TEST( "Norm(4)" ), CLEAR( "Norm(4)" ),
      SET( "Norm(0)=1" ), GET( "Norm(0)" ),
      SET( "Norm=1" ), GET( "Norm" ),
      SET( "Norm(1)=x" ), SET( "Norm(1)" ),
      SETC( "Norm(3)", "0.25" ), SEE( "Norm(3)" ),
   } },

/* RootCorner, in either case and with white space; an unusable value is
   given first in its string and after another setting, since C prints the
   value from the byte before the setting (c-library-quirks.md). */
   { "rootcorner", "test1", {
      SEE( "RootCorner" ),
      SET( "RootCorner=ULU" ), SEE( "RootCorner" ),
      SET( "rootcorner=uuu" ), GET( "RootCorner" ),
      SET( "RootCorner=uLu  " ), GET( "RootCorner" ),
      SET( "RootCorner=XYZ" ), GET( "RootCorner" ),
      SET( "Norm(1)=2,RootCorner=XYZ" ), GET( "RootCorner" ),
      SET( "Norm(1)=2,RootCorner= LLU" ), GET( "RootCorner" ),
      SET( "Norm(1)=2,RootCorner=" ), GET( "RootCorner" ),
      SET( "RootCorner=LUL" ),
      CLEAR( "RootCorner" ), SEE( "RootCorner" ),
      SET( "RootCorner=UUL" ),
   } },

/* Each spelling of each plane suffix reaches the Plot it names, and no
   other. */
   { "suffixes", "null", {
      SET( "Colour_XY(Border)=3" ), PTESTS( "Colour(Border)" ),
      PGET( 0, "Colour(Border)" ), SEE( "Colour_XY(Border)" ),
      SEE( "Colour(Border)" ),
      CLEAR( "Colour_YX(Border)" ), PTESTS( "Colour(Border)" ),
      SET( "Colour_YX(Border)=4" ), PTESTS( "Colour(Border)" ),
      CLEAR( "Colour_XY(Border)" ),
      SET( "Colour_XZ(Border)=5" ), PTESTS( "Colour(Border)" ),
      SEE( "Colour_XZ(Border)" ), SEE( "Colour_ZX(Border)" ),
      CLEAR( "Colour_ZX(Border)" ), PTESTS( "Colour(Border)" ),
      SET( "COLOUR_ZX(BORDER)=6" ), PTESTS( "Colour(Border)" ),
      CLEAR( "colour_xz(border)" ),
      SET( "Colour_YZ(Border)=7" ), PTESTS( "Colour(Border)" ),
      SEE( "Colour_ZY(Border)" ),
      CLEAR( "Colour_ZY(Border)" ), PTESTS( "Colour(Border)" ),
      SET( "colour_Zy(border)=8" ), PTESTS( "Colour(Border)" ),
      SEE( "Colour_yz(Border)" ),
      SET( "Width_XZ(Border)=2" ), PTESTS( "Width(Border)" ),
      SEE( "Width_XZ(Border)" ), SEE( "Width_YZ(Border)" ),
      SET( "Grid_XY=1" ), PTESTS( "Grid" ), SEE( "Grid_XY" ), TEST( "Grid" ),
      SET( "Colour_YZ=2" ), PTESTS( "Colour(Axis1)" ),
      SET( "Gap_XY(1)=0.25" ), PTESTS( "Gap(1)" ), SEE( "Gap_XY(1)" ),
      TEST( "Gap(1)" ), CLEAR( "Gap_XY(1)" ), PTESTS( "Gap(1)" ),
      SET( "Label_YZ(2)=Z" ), PGET( 2, "Label(2)" ), SEE( "Label_YZ(2)" ),
      GET( "Label(3)" ),
      SET( "Title_XZ=t" ), PGET( 1, "Title" ), GET( "Title" ),
      SET( "MinTick_XZ(2)=3,Title=whole" ), PGET( 1, "MinTick(2)" ),
      GET( "Title" ),
      SET( "Title_XY=a_xy" ), SET( "Title_XY=a_XY" ), PGET( 0, "Title" ),
      SET( "Grid_XYZ=1" ), SET( "Grid_X=1" ), SET( "Grid_XX=1" ),
      GET( "Grid_XYZ" ), TEST( "Grid_X" ), CLEAR( "Grid_XX" ),
      SET( "Norm_XY(1)=1" ), GET( "RootCorner_XY" ), TEST( "Norm_YZ" ),
      CLEAR( "RootCorner_ZX" ),
      GET( "Grid_XYq" ), TEST( "Grid_XYq" ), CLEAR( "Grid_XYq" ),
      SET( "Grid_XY2=1" ),
      GET( "Class_XY" ), GET( "Class" ),
   } },

/* Names the Plot3D passes on to the Plot class: per-axis ones on axes 1 to
   3, with and without an index, element styles, those it keeps to its Plot
   part, and Frame attributes through the Plot part. */
   { "plot", "test1", {
      SET( "MinTick(3)=5" ), SEE( "MinTick(3)" ),
      PTESTS( "MinTick(2)" ), PGET( 1, "MinTick(2)" ),
      SET( "Gap(1)=0.001" ), SEE( "Gap(1)" ),
      SET( "Gap=0.002" ), SEE( "Gap(2)" ), TEST( "Gap" ), SET( "Gap(3)=200" ),
      SET( "Gap(4)=1" ), GET( "Gap(4)" ), TEST( "Gap(4)" ), CLEAR( "Gap(4)" ),
      SET( "Gap(0)=1" ),
      SEE( "NumLabGap(1)" ), SEE( "NumLabGap" ),
      SET( "LabelUp(3)=1" ), SEE( "LabelUp(3)" ), SEE( "LabelUp" ),
      SET( "LogPlot=1" ), SET( "LogPlot(3)=1" ), SEE( "LogPlot(1)" ),
      SET( "DrawAxes=0" ), SEE( "DrawAxes(2)" ),
      SET( "Colour(Axis3)=2" ), SEE( "Colour(Axis3)" ),
      PTESTS( "Colour(Axis2)" ),
      SET( "Colour=4" ), SEE( "Colour" ), SEE( "Colour(Border)" ),
      SET( "Width(Axes)=3" ), SEE( "Width(Axis1)" ),
      SET( "Style(Fred)=1" ), GET( "Style(Fred)" ), TEST( "Style(Fred)" ),
      CLEAR( "Style(Fred)" ),
      SET( "Edge(1)=right" ), SEE( "Edge(1)" ), PTESTS( "Edge(1)" ),
      SET( "Edge(4)=left" ), GET( "Edge(4)" ), SET( "Edge(1)=middle" ),
      SET( "DrawTitle=1,TitleGap=0.5,Title=ignored" ),
      SEE( "DrawTitle" ), SEE( "TitleGap" ), SEE( "Title" ), PTESTS( "TitleGap" ),
      SET( "Labelling=interior" ), SEE( "Labelling" ), PTESTS( "Labelling" ),
      SET( "Grid=1" ), SEE( "Grid" ),
      SET( "Tol=0.02" ), SEE( "Tol" ),
      SET( "TextGapType=plot" ), SEE( "TextGapType" ),
      SEE( "Class" ), SEE( "Nframe" ), SEE( "Current" ), SEE( "Base" ),
      SET( "Label(3)=Z axis" ), SEE( "Label(3)" ), PGET( 1, "Label(2)" ),
      SET( "Label(4)=no" ),
      SET( "Fred=1" ), GET( "Fred" ), TEST( "Fred" ), CLEAR( "Fred" ),
      SET( "Nframe=2" ), CLEAR( "Nframe" ),
      CLEAR( "MinTick(3),Gap(1),Colour,DrawTitle" ),
      TEST( "MinTick(3)" ), TEST( "Gap(1)" ), SEE( "Colour(Border)" ),
      CLEAR( "Gap(4)" ),
   } },

/* A setting that succeeds but leaves the inner Plots unable to draw: the
   grids that bring them up to date fail, after the setting and after each
   later one. */
   { "update_fails", "test1", {
      SET( "Gap=200" ), SEE( "Gap(3)" ), SEE( "Gap(1)" ),
      SET( "MinTick(1)=3" ), TEST( "MinTick(1)" ),
      CLEAR( "Gap(1)" ), TEST( "Gap(1)" ), CLEAR( "Gap(2)" ),
      SET( "MinTick(2)=2" ), SEE( "MinTick(2)" ),
   } },

/* The current Frame changed through the strings, and a Frame attribute
   that changes the Mapping to the current Frame, which the FrameSet keeps
   in step by remapping it. */
   { "current", "test1", {
      SEE( "Current" ), SET( "Current=2" ), SEE( "Current" ),
      PGET( 0, "Domain" ), PGET( 1, "Domain" ),
      SET( "Current=4" ), CLEAR( "Current" ), GET( "Current" ),
      SET( "Current=PIXEL" ), GET( "Current" ),
      SET( "Current=7" ), GET( "Current" ),
      CLEAR( "Current" ),
      SET( "System(1)=GALACTIC" ), GET( "System(1)" ), PGET( 0, "System(1)" ),
      SET( "Base=3" ), GET( "Base" ), CLEAR( "Base" ),
   } },

/* Settings that fail part way through a string. */
   { "failing", "null", {
      SET( "Grid=1,Gap(4)=1,Border=1" ), SEE( "Grid" ), TEST( "Border" ),
      SET( "MinTick(1)=3,Fred=1" ), SEE( "MinTick(1)" ),
      CLEAR( "MinTick(1),Fred,Grid" ), TEST( "MinTick(1)" ), SEE( "Grid" ),
   } },

/* Values a grid would use: the Plot3D and its inner Plots find them by
   drawing. */
   { "drawn_defaults", "test1", {
      GET( "Gap(1)" ), GET( "Gap" ), GET( "Grid" ), GET( "Border" ),
      GET( "Labelling" ), GET( "Edge(1)" ), GET( "MinTick(3)" ),
      GET( "LabelAt(1)" ), GET( "Centre(2)" ), GET( "LogGap(1)" ),
      GET( "LogLabel(1)" ), GET( "LogTicks(1)" ), GET( "TextLab(1)" ),
      GET( "LabelUnits(1)" ), GET( "MajTickLen(1)" ),
      GET( "Gap_XY(1)" ), GET( "Grid_YZ" ), GET( "MinTick_XZ(1)" ), GET( "Edge_XZ(2)" ),
      GET( "Labelling_XY" ),
      GET( "Gap(4)" ), GET( "Edge(4)" ), GET( "Gap_XY(3)" ),
   } },

/* testcorruptinput.c's over-long names: 300 "x"s with an axis index, as a
   name and as a setting, and with a plane suffix; and a name whose plane
   is longer than any plane. */
   { "long_names", "null", {
      CLEAR( long_index ), GET( long_index ), TEST( long_index ),
      SET( long_index_set ),
      CLEAR( long_plane ), GET( long_plane ), TEST( long_plane ),
      SET( long_plane_set ),
      CLEAR( LONG_SPEC ), GET( LONG_SPEC ), TEST( LONG_SPEC ),
      SET( LONG_SPEC "=1" ),
   } },
};

/* The Rust name of an error status. */
static const char *code_name( int code ) {
   switch( code ) {
      case AST__BADAT: return "Badat";
      case AST__NOWRT: return "Nowrt";
      case AST__ATTIN: return "Attin";
      case AST__AXIIN: return "Axiin";
      case AST__OPT: return "Opt";
      case AST__INTER: return "Inter";
      case AST__FRMIN: return "Frmin";
      case AST__ILOST: return "Ilost";
      case AST__GRFER: return "Grfer";
      case AST__3DFSET: return "Threedfset";
      case AST__PLFMT: return "Plfmt";
      case AST__ZERAX: return "Zerax";
      default:
         fprintf( stderr, "status %d has no name in code_name\n", code );
         exit( 1 );
   }
}

/* A Rust string literal, with control characters escaped. */
static void rs( const char *s ) {
   putchar( '"' );
   for( ; *s; s++ ) {
      unsigned char c = (unsigned char) *s;
      if( c == '"' || c == '\\' ) {
         putchar( '\\' );
         putchar( c );
      } else if( c == '\n' ) {
         fputs( "\\n", stdout );
      } else if( c < 0x20 || c == 0x7f ) {
         printf( "\\x%02x", c );
      } else {
         putchar( c );
      }
   }
   putchar( '"' );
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

/* The Plot3D a case's object id names: "test1", over plot3d-test1.ast with
   the box of the fixture rows, or "null", over a default 3-D Frame. */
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

static AstPlot *inner( AstPlot3D *p, int k ) {
   return k == 0 ? p->plotxy : ( k == 1 ? p->plotxz : p->plotyz );
}

/* Print the outcome of the operation just applied when it failed. */
static int failed( void ) {
   int i;
   if( astOK ) {
      if( nmsg ) {
         fprintf( stderr, "messages without an error status\n" );
         exit( 1 );
      }
      return 0;
   }
   printf( "Out::Err(E::%s, &[", code_name( astStatus ) );
   for( i = 0; i < nmsg; i++ ) {
      if( i ) printf( ", " );
      rs( msgs[ i ] );
   }
   printf( "])" );
   astClearStatus;
   nmsg = 0;
   return 1;
}

int main( void ) {
   size_t c;
   astWatch( status );

   memset( long_index, 'x', 300 );
   strcpy( long_index + 300, "(1)" );
   memset( long_index_set, 'x', 300 );
   strcpy( long_index_set + 300, "(1)=1" );
   memset( long_plane, 'x', 300 );
   strcpy( long_plane + 300, "_xy" );
   memset( long_plane_set, 'x', 300 );
   strcpy( long_plane_set + 300, "_xy=1" );

   printf( "// Generated by tools/oracle_fixtures/plot3d_attr_strings_probe.c\n"
           "// against the C library at the submodule pin. Do not edit.\n\n"
           "use starlink_ast::error::ErrorCode as E;\n\n"
           "/// One operation on a case's Plot3D.\n"
           "#[derive(Debug, Clone, Copy, PartialEq)]\n"
           "pub enum Op {\n"
           "    /// `astSet( p3d, \"%%s\", settings )`.\n"
           "    Set(&'static str),\n"
           "    /// `astSetC( p3d, name, value )`.\n"
           "    SetC(&'static str, &'static str),\n"
           "    /// `astGetC( p3d, name )`.\n"
           "    Get(&'static str),\n"
           "    /// `astTest( p3d, name )`.\n"
           "    Test(&'static str),\n"
           "    /// `astClear( p3d, names )`.\n"
           "    Clear(&'static str),\n"
           "    /// `astGetC` on inner Plot 0 (XY), 1 (XZ) or 2 (YZ).\n"
           "    PlaneGet(usize, &'static str),\n"
           "    /// `astTest` on an inner Plot.\n"
           "    PlaneTest(usize, &'static str),\n"
           "}\n\n"
           "/// What the C library did with an operation: an error is its\n"
           "/// status and every message reported, in order.\n"
           "#[derive(Debug, Clone, PartialEq)]\n"
           "pub enum Out {\n"
           "    Done,\n"
           "    Value(&'static str),\n"
           "    Flag(bool),\n"
           "    Err(E, &'static [&'static str]),\n"
           "}\n\n"
           "/// A case: the Plot3D the probe builds (\"test1\" or \"null\"), the\n"
           "/// operations with C's outcomes, and the Native dump of the Plot3D\n"
           "/// afterwards, as `astToString` writes it.\n"
           "pub struct Case {\n"
           "    pub name: &'static str,\n"
           "    pub object: &'static str,\n"
           "    pub ops: &'static [(Op, Out)],\n"
           "    pub dump: &'static str,\n"
           "}\n\n"
           "pub const CASES: &[Case] = &[\n" );

   for( c = 0; c < sizeof( cases ) / sizeof( cases[ 0 ] ); c++ ) {
      const struct acase *ac = &cases[ c ];
      const struct op *op;
      AstPlot3D *p = make_plot3d( ac->object );
      char *dump;
      if( !astOK ) {
         fprintf( stderr, "case %s: cannot make the Plot3D\n", ac->name );
         return 1;
      }
      printf( "    Case {\n        name: " );
      rs( ac->name );
      printf( ",\n        object: " );
      rs( ac->object );
      printf( ",\n        ops: &[\n" );
      for( op = ac->ops; op->kind != OP_END; op++ ) {
         const char *value;
         int flag;
         printf( "            (" );
         switch( op->kind ) {
            case OP_SET:
               printf( "Op::Set(" ); rs( op->a ); printf( "), " );
               astSet( p, "%s", status, op->a );
               if( !failed() ) printf( "Out::Done" );
               break;
            case OP_SETC:
               printf( "Op::SetC(" ); rs( op->a ); printf( ", " );
               rs( op->b ); printf( "), " );
               astSetC( p, op->a, op->b );
               if( !failed() ) printf( "Out::Done" );
               break;
            case OP_GET:
               printf( "Op::Get(" ); rs( op->a ); printf( "), " );
               value = astGetC( p, op->a );
               if( !failed() ) {
                  printf( "Out::Value(" ); rs( value ); printf( ")" );
               }
               break;
            case OP_TEST:
               printf( "Op::Test(" ); rs( op->a ); printf( "), " );
               flag = astTest( p, op->a );
               if( !failed() ) printf( "Out::Flag(%s)", flag ? "true" : "false" );
               break;
            case OP_CLEAR:
               printf( "Op::Clear(" ); rs( op->a ); printf( "), " );
               astClear( p, op->a );
               if( !failed() ) printf( "Out::Done" );
               break;
            case OP_PGET:
               printf( "Op::PlaneGet(%d, ", op->plane ); rs( op->a ); printf( "), " );
               value = astGetC( inner( p, op->plane ), op->a );
               if( !failed() ) {
                  printf( "Out::Value(" ); rs( value ); printf( ")" );
               }
               break;
            default:
               printf( "Op::PlaneTest(%d, ", op->plane ); rs( op->a ); printf( "), " );
               flag = astTest( inner( p, op->plane ), op->a );
               if( !failed() ) printf( "Out::Flag(%s)", flag ? "true" : "false" );
               break;
         }
         printf( "),\n" );
      }
      dump = astToString( p );
      if( !astOK || !dump ) {
         fprintf( stderr, "case %s: cannot dump the Plot3D\n", ac->name );
         return 1;
      }
      printf( "        ],\n        dump: r###\"%s\"###,\n    },\n", dump );
      dump = astFree( dump );
      p = astAnnul( p );
   }
   printf( "];\n" );
   return astOK ? 0 : 1;
}
