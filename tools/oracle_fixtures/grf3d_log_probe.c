/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* grf3d_log_probe -- drive C's grf3d_log.c (the logging 3-D graphics module)
 * through a fixed sequence of calls covering every function of grf3d.h and
 * every attribute, and capture what each call returns and the call log.
 *
 * Prints Rust source for crates/starlink-ast/tests/grf3d_log_oracle/cases.rs:
 *
 *   ./grf3d_log_probe > ../../crates/starlink-ast/tests/grf3d_log_oracle/cases.rs
 *
 * Build from reference/starlink-ast/build (configured with
 * -DCMAKE_C_FLAGS=-ffp-contract=off), compiling grf3d_log.c in. grf3d_log.c
 * needs the generated headers in build/src and HAVE_CONFIG_H, the library
 * still needs the 2-D Grf, which the stub libraries supply, and the error
 * path calls astPutErr, which the ast_err library supplies and must be
 * linked whole:
 *
 *   cc -ffp-contract=off -O3 -DHAVE_CONFIG_H -I. -Isrc -I../src -I.. \
 *      ../../../tools/oracle_fixtures/grf3d_log_probe.c ../src/grf3d_log.c \
 *      -L. -last -last_pal -last_cminpack -last_grf_2.0 -last_grf_3.2 \
 *      -last_grf_5.6 -Wl,-force_load,libast_err.a \
 *      -lm -Wl,-rpath,$PWD -o ../../../tools/oracle_fixtures/grf3d_log_probe
 *
 * On Linux, link the error library with
 * -Wl,--whole-archive libast_err.a -Wl,--no-whole-archive in place of
 * -Wl,-force_load,libast_err.a, and add -lyaml.
 *
 * The log goes to a temporary file, read back after each call, so that the
 * log printed is the whole log in order. Every justification is one of the
 * two-character codes the port's typed justification can express.
 */
#include <float.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ast.h"
#include "grf.h"
#include "grf3d.h"
#include "grf3d_log.h"

enum kind { QCH, TXEXT, TEXT, LINE, MARK, ATTR, CAP, FLUSH, SETSCALE };

struct call {
   enum kind kind;
   const char *text;     /* TXEXT, TEXT */
   float ref[ 3 ];       /* TXEXT, TEXT */
   const char *just;     /* TXEXT, TEXT */
   float up[ 3 ];        /* TXEXT, TEXT */
   float norm[ 3 ];      /* TXEXT, TEXT, MARK */
   int n;                /* LINE, MARK */
   float px[ 3 ], py[ 3 ], pz[ 3 ];
   int ival;             /* MARK type, ATTR attribute, CAP capability */
   double value;         /* ATTR value (AST__BAD queries), SETSCALE scale */
   int ival2;            /* ATTR primitive, CAP value */
};

#define V3( a, b, c ) { a, b, c }
#define UP V3( 0.0f, 1.0f, 0.0f )
#define NORM V3( 0.0f, 0.0f, 1.0f )
#define ORIGIN V3( 0.0f, 0.0f, 0.0f )
#define TX( t, r, j, u, nm ) { TXEXT, t, r, j, u, nm, 0, {0}, {0}, {0}, 0, 0.0, 0 }
#define TT( t, r, j, u, nm ) { TEXT, t, r, j, u, nm, 0, {0}, {0}, {0}, 0, 0.0, 0 }
#define AT( a, v, p ) { ATTR, NULL, {0}, NULL, {0}, {0}, 0, {0}, {0}, {0}, a, v, p }
#define CP( c, v ) { CAP, NULL, {0}, NULL, {0}, {0}, 0, {0}, {0}, {0}, c, 0.0, v }
#define SC( s ) { SETSCALE, NULL, {0}, NULL, {0}, {0}, 0, {0}, {0}, {0}, 0, s, 0 }
#define SIMPLE( k ) { k, NULL, {0}, NULL, {0}, {0}, 0, {0}, {0}, {0}, 0, 0.0, 0 }
#define LABEL( j ) TX( "Label", V3( 0.3f, 0.4f, 0.5f ), j, UP, NORM )

static const struct call calls[] = {
   /* The character height and the box at each text size, a size of zero
      or less counting as 1. */
   SIMPLE( QCH ),
   AT( GRF__SIZE, 2.0, GRF__TEXT ),
   SIMPLE( QCH ),
   TX( "ab", ORIGIN, "BL", UP, NORM ),
   AT( GRF__SIZE, 0.0, GRF__TEXT ),
   SIMPLE( QCH ),
   TX( "ab", ORIGIN, "BL", UP, NORM ),
   AT( GRF__SIZE, -1.0, GRF__TEXT ),
   SIMPLE( QCH ),
   TX( "ab", ORIGIN, "BL", UP, NORM ),
   AT( GRF__SIZE, 1.0, GRF__TEXT ),
   /* Every justification. */
   LABEL( "TL" ), LABEL( "TC" ), LABEL( "TR" ),
   LABEL( "CL" ), LABEL( "CC" ), LABEL( "CR" ),
   LABEL( "BL" ), LABEL( "BC" ), LABEL( "BR" ),
   LABEL( "ML" ), LABEL( "MC" ), LABEL( "MR" ),
   /* The text planes of testgrf3dlog.c's test_txext: an offset reference
      point, a tilted up vector, a reversed normal, a non-unit x normal
      with z up; then an oblique plane. */
   TX( "ab", V3( 1.0f, 2.0f, 3.0f ), "BL", UP, NORM ),
   TX( "ab", ORIGIN, "BL", V3( 0.0f, 1.0f, 1.0f ), NORM ),
   TX( "ab", ORIGIN, "BL", UP, V3( 0.0f, 0.0f, -1.0f ) ),
   TX( "ab", ORIGIN, "BL", V3( 0.0f, 0.0f, 2.0f ), V3( 5.0f, 0.0f, 0.0f ) ),
   TX( "Oblique", V3( 0.123f, -0.456f, 0.789f ), "CR", V3( 0.3f, 0.7f, 0.2f ),
       V3( 0.1f, -0.4f, 0.9f ) ),
   TX( "Oblique", V3( 0.123f, -0.456f, 0.789f ), "TC", V3( -0.6f, 0.1f, 0.35f ),
       V3( 0.7f, 0.7f, -0.1f ) ),
   /* The scale. */
   SC( 100.0 ),
   SIMPLE( QCH ),
   TX( "ab", ORIGIN, "BL", UP, NORM ),
   SC( 200.0 ),
   SIMPLE( QCH ),
   /* Planes that are not planes. */
   TX( "ab", ORIGIN, "BL", UP, ORIGIN ),
   TX( "ab", ORIGIN, "BL", NORM, NORM ),
   /* Special texts: empty, multibyte, quoted. */
   TX( "", V3( 0.1f, 0.2f, 0.3f ), "CC", UP, NORM ),
   TX( "a\xc2\xb0", V3( 0.1f, 0.2f, 0.3f ), "CC", UP, NORM ),
   TX( "say \"hi\"", V3( 0.1f, 0.2f, 0.3f ), "BL", UP, NORM ),
   /* Text. */
   TT( "hi", V3( 0.1f, 0.2f, 0.3f ), "CC", UP, NORM ),
   TT( "hi", V3( 0.1f, 0.2f, 0.3f ), "ML", UP, NORM ),
   TT( "hi", V3( 0.1f, 0.2f, 0.3f ), "MC", UP, NORM ),
   TT( "hi", V3( 0.1f, 0.2f, 0.3f ), "MR", UP, NORM ),
   TT( "", ORIGIN, "TL", V3( 0.0f, 1.0f, 1.0f ), V3( 0.0f, 0.0f, -1.0f ) ),
   TT( "a\xc2\xb0", V3( -1.5f, 2.25f, 0.0625f ), "BR", UP, NORM ),
   TT( "say \"hi\"", ORIGIN, "TC", UP, NORM ),
   /* Lines and marks. */
   { LINE, NULL, {0}, NULL, {0}, {0}, 3, {0.0f, 1.0f, 0.5f}, {0.0f, 0.5f, 0.5f},
     {0.0f, 0.25f, 0.125f}, 0, 0.0, 0 },
   { LINE, NULL, {0}, NULL, {0}, {0}, 0, {0}, {0}, {0}, 0, 0.0, 0 },
   { MARK, NULL, {0}, NULL, {0}, NORM, 2, {0.0f, 1.0f}, {0.0f, 0.5f},
     {0.0f, 0.25f}, 2, 0.0, 0 },
   { MARK, NULL, {0}, NULL, {0}, V3( 0.6f, -0.8f, 0.0f ), 0, {0}, {0}, {0}, 5,
     0.0, 0 },
   /* Every attribute set and queried for every primitive. */
   AT( GRF__STYLE, 2.0, GRF__TEXT ), AT( GRF__STYLE, AST__BAD, GRF__TEXT ),
   AT( GRF__STYLE, 3.0, GRF__LINE ), AT( GRF__STYLE, AST__BAD, GRF__LINE ),
   AT( GRF__STYLE, 4.0, GRF__MARK ), AT( GRF__STYLE, AST__BAD, GRF__MARK ),
   AT( GRF__WIDTH, 1.5, GRF__TEXT ), AT( GRF__WIDTH, AST__BAD, GRF__TEXT ),
   AT( GRF__WIDTH, 3.4, GRF__LINE ), AT( GRF__WIDTH, AST__BAD, GRF__LINE ),
   AT( GRF__WIDTH, 0.25, GRF__MARK ), AT( GRF__WIDTH, AST__BAD, GRF__MARK ),
   AT( GRF__SIZE, 1.7, GRF__TEXT ), AT( GRF__SIZE, AST__BAD, GRF__TEXT ),
   AT( GRF__SIZE, 0.8, GRF__LINE ), AT( GRF__SIZE, AST__BAD, GRF__LINE ),
   AT( GRF__SIZE, 1.25, GRF__MARK ), AT( GRF__SIZE, AST__BAD, GRF__MARK ),
   AT( GRF__FONT, 2.0, GRF__TEXT ), AT( GRF__FONT, AST__BAD, GRF__TEXT ),
   AT( GRF__FONT, 3.0, GRF__LINE ), AT( GRF__FONT, AST__BAD, GRF__LINE ),
   AT( GRF__FONT, -1.0, GRF__MARK ), AT( GRF__FONT, AST__BAD, GRF__MARK ),
   AT( GRF__COLOUR, 15.0, GRF__TEXT ), AT( GRF__COLOUR, AST__BAD, GRF__TEXT ),
   AT( GRF__COLOUR, 3.0, GRF__LINE ), AT( GRF__COLOUR, AST__BAD, GRF__LINE ),
   AT( GRF__COLOUR, 2.6, GRF__MARK ), AT( GRF__COLOUR, AST__BAD, GRF__MARK ),
   /* The text size of 1.7 set above, in a box and a height. */
   SIMPLE( QCH ),
   TX( "Sized", V3( 0.3f, 0.4f, 0.5f ), "CC", UP, NORM ),
   /* Every capability, then a flush. */
   CP( GRF__ESC, 1 ), CP( GRF__ESC, 0 ),
   CP( GRF__MJUST, 1 ), CP( GRF__MJUST, 0 ),
   CP( GRF__SCALES, 1 ), CP( GRF__SCALES, 0 ),
   SIMPLE( FLUSH ),
};
#define NCALL ( (int)( sizeof( calls ) / sizeof( calls[ 0 ] ) ) )

/* A float as a Rust literal that reads back exactly. */
static void f32lit( float v ) {
   char buf[ 40 ];
   snprintf( buf, sizeof( buf ), "%.9g", (double) v );
   fputs( buf, stdout );
   if( !strpbrk( buf, ".en" ) ) fputs( ".0", stdout );
}

static void f64lit( double v ) {
   char buf[ 40 ];
   snprintf( buf, sizeof( buf ), "%.17g", v );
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

/* A Rust slice literal. */
static void f32arr( int n, const float *v ) {
   int i;
   printf( "&[" );
   for( i = 0; i < n; i++ ) { if( i ) printf( ", " ); f32lit( v[ i ] ); }
   printf( "]" );
}

/* A Rust [f32; 3] literal. */
static void f32vec( const float *v ) {
   printf( "[" ); f32lit( v[ 0 ] ); printf( ", " ); f32lit( v[ 1 ] );
   printf( ", " ); f32lit( v[ 2 ] ); printf( "]" );
}

static const char *attr_name( int a ) {
   static const char *n[] = { "Style", "Width", "Size", "Font", "Colour" };
   return n[ a ];
}
static const char *prim_name( int p ) {
   static const char *n[] = { "Text", "Line", "Mark" };
   return n[ p ];
}
static const char *cap_name( int c ) {
   static const char *n[] = { "Escapes", "MJust", "Scales" };
   return n[ c ];
}

/* The log read back so far, and where the next read starts. */
static char *logtext = NULL;
static size_t loglen = 0;
static long logpos = 0;

/* Append what the last call wrote to the log. */
static void read_log( FILE *fp ) {
   int c;
   fflush( fp );
   fseek( fp, logpos, SEEK_SET );
   while( ( c = fgetc( fp ) ) != EOF ) {
      logtext = realloc( logtext, loglen + 1 );
      logtext[ loglen++ ] = (char) c;
   }
   logpos = ftell( fp );
}

int main( void ) {
   int status = 0, i;
   FILE *logf = tmpfile();
   astWatch( &status );
   astGrf3DLogInit( logf );

   printf( "// Generated by tools/oracle_fixtures/grf3d_log_probe.c.\n"
           "// Do not edit.\n\n"
           "// Each value is printed with enough digits to read back exactly.\n"
           "#![allow(clippy::excessive_precision, clippy::approx_constant)]\n\n"
           "/// One call of C's 3-D graphics interface, with its arguments; a\n"
           "/// justification is C's two-character code.\n"
           "#[derive(Debug)]\n"
           "pub enum Call {\n"
           "    Qch,\n"
           "    TxExt(&'static str, [f32; 3], &'static str, [f32; 3], [f32; 3]),\n"
           "    Text(&'static str, [f32; 3], &'static str, [f32; 3], [f32; 3]),\n"
           "    Line(&'static [f32], &'static [f32], &'static [f32]),\n"
           "    Mark(&'static [f32], &'static [f32], &'static [f32], i32, [f32; 3]),\n"
           "    Attr(&'static str, Option<f64>, &'static str),\n"
           "    Cap(&'static str, i32),\n"
           "    Flush,\n"
           "    SetScale(f64),\n"
           "}\n\n"
           "/// What a call returned.\n"
           "#[derive(Debug)]\n"
           "pub enum Expected {\n"
           "    Done,\n"
           "    Value(f32),\n"
           "    Box3d(&'static [f32], &'static [f32], &'static [f32], [f32; 3]),\n"
           "    Previous(f64),\n"
           "    Cap(bool),\n"
           "    Error,\n"
           "}\n\n"
           "/// The number of calls the probe made.\n"
           "pub const NCALLS: usize = %d;\n\n"
           "pub const CALLS: &[(Call, Expected)] = &[\n", NCALL );

   for( i = 0; i < NCALL; i++ ) {
      const struct call *c = calls + i;
      float ch, xb[ 4 ], yb[ 4 ], zb[ 4 ], bl[ 3 ];
      float ref[ 3 ], up[ 3 ], norm[ 3 ], px[ 3 ], py[ 3 ], pz[ 3 ];
      double old;
      int r;

      /* The C interface takes non-const arrays. */
      memcpy( ref, c->ref, sizeof( ref ) );
      memcpy( up, c->up, sizeof( up ) );
      memcpy( norm, c->norm, sizeof( norm ) );
      memcpy( px, c->px, sizeof( px ) );
      memcpy( py, c->py, sizeof( py ) );
      memcpy( pz, c->pz, sizeof( pz ) );

      printf( "    (" );
      switch( c->kind ) {
      case QCH:
         r = astG3DQch( &ch );
         printf( "Call::Qch, Expected::Value(" ); f32lit( ch ); printf( ")" );
         break;
      case TXEXT:
         r = astG3DTxExt( c->text, ref, c->just, up, norm, xb, yb, zb, bl );
         printf( "Call::TxExt(" ); rstr( c->text ); printf( ", " ); f32vec( c->ref );
         printf( ", " ); rstr( c->just ); printf( ", " ); f32vec( c->up );
         printf( ", " ); f32vec( c->norm ); printf( "), " );
         if( !astOK || !r ) {
            astClearStatus;
            printf( "Expected::Error" );
         } else {
            printf( "Expected::Box3d(" ); f32arr( 4, xb ); printf( ", " );
            f32arr( 4, yb ); printf( ", " ); f32arr( 4, zb ); printf( ", " );
            f32vec( bl ); printf( ")" );
         }
         break;
      case TEXT:
         r = astG3DText( c->text, ref, c->just, up, norm );
         printf( "Call::Text(" ); rstr( c->text ); printf( ", " ); f32vec( c->ref );
         printf( ", " ); rstr( c->just ); printf( ", " ); f32vec( c->up );
         printf( ", " ); f32vec( c->norm ); printf( "), Expected::Done" );
         break;
      case LINE:
         r = astG3DLine( c->n, px, py, pz );
         printf( "Call::Line(" ); f32arr( c->n, c->px ); printf( ", " );
         f32arr( c->n, c->py ); printf( ", " ); f32arr( c->n, c->pz );
         printf( "), Expected::Done" );
         break;
      case MARK:
         r = astG3DMark( c->n, px, py, pz, c->ival, norm );
         printf( "Call::Mark(" ); f32arr( c->n, c->px ); printf( ", " );
         f32arr( c->n, c->py ); printf( ", " ); f32arr( c->n, c->pz );
         printf( ", %d, ", c->ival ); f32vec( c->norm );
         printf( "), Expected::Done" );
         break;
      case ATTR:
         r = astG3DAttr( c->ival, c->value, &old, c->ival2 );
         printf( "Call::Attr(\"%s\", ", attr_name( c->ival ) );
         if( c->value == AST__BAD ) printf( "None" );
         else { printf( "Some(" ); f64lit( c->value ); printf( ")" ); }
         printf( ", \"%s\"), Expected::Previous(", prim_name( c->ival2 ) );
         f64lit( old ); printf( ")" );
         break;
      case CAP:
         r = astG3DCap( c->ival, c->ival2 );
         printf( "Call::Cap(\"%s\", %d), Expected::Cap(%s)", cap_name( c->ival ),
                 c->ival2, r ? "true" : "false" );
         break;
      case FLUSH:
         r = astG3DFlush();
         printf( "Call::Flush, Expected::Done" );
         break;
      case SETSCALE:
         astGrf3DLogSetScale( c->value );
         r = 1;
         printf( "Call::SetScale(" ); f64lit( c->value );
         printf( "), Expected::Done" );
         break;
      }
      (void) r;
      printf( "),\n" );
      read_log( logf );
   }

   /* astGrf3DLogClose detaches the log; it has been read already. */
   astGrf3DLogClose();
   printf( "];\n\n/// The call log.\npub const LOG: &str = r##\"" );
   if( loglen ) fwrite( logtext, 1, loglen, stdout );
   printf( "\"##;\n" );
   free( logtext );
   return astOK ? 0 : 1;
}
