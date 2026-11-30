/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* plot3d_native_probe -- capture the Native dumps of Plot3Ds (plot3d.c Dump,
 * after plot.c Dump for the Plot part) as Channels with Comment true write
 * them at Full -1, 0 and 1.
 *
 * The Plot3Ds are those of plot3d_construct_probe.c's construction cases,
 * built from the same Frames with the same boxes, the test1 Plot3D with
 * "Norm(2)=0.5,RootCorner=ULU" set, and the test1 Plot3D with per-axis Plot
 * attributes set on the inner Plot that labels world axis 1 alone. At Full 0 and 1 a dump holds unset
 * values as comments, which Plot's Dump reads through the Plot3D's own
 * getters (for a per-axis Plot attribute, the value of the inner Plot that
 * labels the axis).
 *
 * At Full 1 C's Object part also writes the unset RefCnt and Nobj, counts of
 * pointers to the Object and of Objects of its class, which describe the C
 * process rather than the Object; the probe leaves those lines out, as
 * fixture_full_dump_probe.c does.
 *
 * The text at Full 1 runs to megabytes, so for it the cases hold only the
 * FNV-1a hash of the text; the others hold the text and its hash. With the
 * argument "text", the probe prints each dump after a line
 * "== <case> <full>" instead, to compare by eye with what the ignored test
 * `write_plot3d_native_dumps` writes.
 *
 * Prints Rust source for crates/starlink-ast/tests/plot3d_native_oracle/cases.rs.
 * Build in reference/starlink-ast/build (configured with
 * -DCMAKE_C_FLAGS=-ffp-contract=off) and run from
 * crates/starlink-ast/tests/fixtures, whose files it reads:
 *
 *   cc -ffp-contract=off -O3 -DHAVE_CONFIG_H -I. -Isrc -I../src -I.. \
 *      ../../../tools/oracle_fixtures/plot3d_native_probe.c ../src/grf_log.c \
 *      -L. -last -last_pal -last_cminpack -last_grf3d_log -lm -Wl,-rpath,$PWD \
 *      -o ../../../tools/oracle_fixtures/plot3d_native_probe
 *   cd ../../../crates/starlink-ast/tests/fixtures && \
 *      ../../../../tools/oracle_fixtures/plot3d_native_probe \
 *      > ../plot3d_native_oracle/cases.rs
 *
 * As plot3d_construct_probe.c, it links the logging 3D graphics library,
 * with no log open, as a working 3D backend for the invisible grids a
 * Plot3D draws while it is built, and defines astPutErr itself, so it does
 * not link libast_err; any error ends the probe.
 */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ast.h"

void astPutErr_( int status_value, const char *message ) {
   (void) status_value;
   fprintf( stderr, "%s\n", message );
}

static char *text;
static size_t ntext;

/* Collect a line of a dump, less the C process's RefCnt and Nobj. */
static void sink( const char *line ) {
   size_t n = strlen( line );
   char key[ 32 ];
   int k = 0;
   if( sscanf( line, "# %31[A-Za-z0-9_] = %n", key, &k ) == 1 && k &&
       ( !strcmp( key, "RefCnt" ) || !strcmp( key, "Nobj" ) ) ) return;
   text = realloc( text, ntext + n + 2 );
   memcpy( text + ntext, line, n );
   ntext += n;
   text[ ntext++ ] = '\n';
   text[ ntext ] = 0;
}

/* The dump a Channel with Comment true and the given Full writes, in a
   buffer the caller frees. */
static char *dump( AstObject *obj, int full ) {
   AstChannel *ch = astChannel( NULL, sink, "Comment=1,Full=%d", full );
   text = NULL;
   ntext = 0;
   astWrite( ch, obj );
   ch = astAnnul( ch );
   return text;
}

static uint64_t fnv1a( const char *s ) {
   uint64_t hash = UINT64_C( 14695981039346656037 );
   for( ; *s; s++ ) {
      hash ^= (unsigned char) *s;
      hash *= UINT64_C( 1099511628211 );
   }
   return hash;
}

static void flit( double value ) {
   char buf[ 40 ];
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

/* A FrameSet read from a FITS header file. */
static AstFrameSet *read_head( const char *path ) {
   char line[ 200 ];
   FILE *fp = fopen( path, "r" );
   AstFitsChan *fc = astFitsChan( NULL, NULL, " " );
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
   AstChannel *ch = astChannel( NULL, NULL, "SourceFile=%s", path );
   AstObject *obj = astRead( ch );
   ch = astAnnul( ch );
   if( !obj ) { fprintf( stderr, "cannot read %s\n", path ); exit( 1 ); }
   return obj;
}

static const float test1_g[ 6 ] = { -1.0f, -1.0f, -1.0f, 1.0f, 1.0f, 1.0f };
static const double test1_b[ 6 ] = { 0.5, 0.5, 0.5, 155.5, 107.5, 1640.5 };

/* The Frame (or FrameSet) a case id names, or NULL for the default, as
   plot3d_construct_probe.c builds it. */
static AstObject *make_frame( const char *id ) {
   if( !strcmp( id, "null" ) ) return NULL;
   if( !strcmp( id, "frame3" ) ) return (AstObject *) astFrame( 3, "Domain=CUBE" );
   if( !strcmp( id, "frame4" ) ) return (AstObject *) astFrame( 4, "Domain=HYPER" );
   if( !strcmp( id, "test1" ) ) return read_ast( "programs/testplot3d/plot3d-test1.ast" );
   if( !strcmp( id, "cube" ) ) return (AstObject *) read_head( "wcsconv/inputs/skyspec3d.head" );
   if( !strcmp( id, "cube_perm" ) ) {
      /* Spectral axis first, then RA and Dec, in both the pixel and the
         world Frames. */
      int perm[ 3 ] = { 3, 1, 2 };
      AstFrameSet *fs = read_head( "wcsconv/inputs/skyspec3d.head" );
      int ci = astGetI( fs, "Current" );
      astSetI( fs, "Current", astGetI( fs, "Base" ) );
      astPermAxes( fs, perm );
      astSetI( fs, "Current", ci );
      astPermAxes( fs, perm );
      return (AstObject *) fs;
   }
   if( !strcmp( id, "skywrap" ) ) {
      AstFrame *b = astFrame( 3, "Domain=PIX" );
      AstFrame *s = (AstFrame *) astSkyFrame( " " );
      AstFrame *f = astFrame( 1, "Domain=EXTRA" );
      AstFrame *c = (AstFrame *) astCmpFrame( s, f, " " );
      AstMapping *m = (AstMapping *) astUnitMap( 3, " " );
      AstFrameSet *fs = astFrameSet( b, " " );
      astAddFrame( fs, AST__BASE, m, c );
      b = astAnnul( b ); s = astAnnul( s ); f = astAnnul( f );
      c = astAnnul( c ); m = astAnnul( m );
      return (AstObject *) fs;
   }
   if( !strcmp( id, "plot3d_of_plot3d" ) ) {
      AstObject *fs = read_ast( "programs/testplot3d/plot3d-test1.ast" );
      AstObject *p = (AstObject *) astPlot3D( fs, test1_g, test1_b, " " );
      fs = astAnnul( fs );
      return p;
   }
   if( !strcmp( id, "region" ) ) return read_ast( "plot3d/inputs/box3d.ast" );
   fprintf( stderr, "unknown frame id %s\n", id );
   exit( 1 );
}

/* plot3d_construct_probe.c's construction cases, in its order, then the
   test1 Plot3D with settings. */
struct native_case { const char *id; float g[ 6 ]; double b[ 6 ]; const char *set; };
static const struct native_case cases[] = {
   { "null", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { 0.0, 0.0, 0.0, 10.0, 20.0, 30.0 }, "" },
   { "frame3", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { 0.0, 0.0, 0.0, 10.0, 20.0, 30.0 }, "" },
   { "frame3", { 1.0f, 0.0f, 1.0f, 0.0f, 1.0f, 0.0f }, { 0.0, 0.0, 0.0, 10.0, 20.0, 30.0 }, "" },
   { "frame4", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { 0.0, 0.0, 0.0, 10.0, 20.0, 30.0 }, "" },
   { "test1", { -1.0f, -1.0f, -1.0f, 1.0f, 1.0f, 1.0f }, { 0.5, 0.5, 0.5, 155.5, 107.5, 1640.5 }, "" },
   { "cube", { -1.0f, -1.0f, -1.0f, 1.0f, 1.0f, 1.0f }, { 0.5, 0.5, 0.5, 100.5, 100.5, 100.5 }, "" },
   { "cube_perm", { -1.0f, -1.0f, -1.0f, 1.0f, 1.0f, 1.0f }, { 0.5, 0.5, 0.5, 100.5, 100.5, 100.5 }, "" },
   { "skywrap", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { 6.0, -0.5, 0.0, 7.0, 0.5, 1.0 }, "" },
   { "plot3d_of_plot3d", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { -1.0, -1.0, -1.0, 1.0, 1.0, 1.0 }, "" },
   { "region", { 0.0f, 0.0f, 0.0f, 1.0f, 1.0f, 1.0f }, { 0.5, 0.5, 0.5, 155.5, 107.5, 1640.5 }, "" },
   { "test1", { -1.0f, -1.0f, -1.0f, 1.0f, 1.0f, 1.0f }, { 0.5, 0.5, 0.5, 155.5, 107.5, 1640.5 },
     "Norm(2)=0.5,RootCorner=ULU" },
   /* Per-axis Plot attributes set on the Plot that labels world axis 1 and
      not on the Plot3D, whose unset values the Plot part's comments then
      show. */
   { "test1", { -1.0f, -1.0f, -1.0f, 1.0f, 1.0f, 1.0f }, { 0.5, 0.5, 0.5, 155.5, 107.5, 1640.5 },
     "LabelUp_XY(1)=1,MinTick_XY(1)=3,NumLabGap_XY(1)=0.05,MajTickLen_XY(1)=0.03" },
};
#define NCASE ( (int)( sizeof( cases ) / sizeof( cases[ 0 ] ) ) )

int main( int argc, char **argv ) {
   static const int fulls[ 3 ] = { -1, 0, 1 };
   int status = 0, i, j, k;
   int text_mode = argc > 1 && !strcmp( argv[ 1 ], "text" );
   astWatch( &status );
   if( text_mode ) goto cases;

   printf( "// Generated by tools/oracle_fixtures/plot3d_native_probe.c.\n"
           "// Do not edit.\n\n"
           "#![allow(clippy::excessive_precision, clippy::approx_constant)]\n\n"
           "/// A Plot3D built from a Frame id of `plot3d_construct_oracle` with a\n"
           "/// graphics box, a base box and the attribute settings `set`, and the\n"
           "/// dump a Channel with Comment true writes of it at Full -1, 0 and 1:\n"
           "/// its text, except at Full 1, and its FNV-1a hash.\n"
           "pub struct NativeCase {\n"
           "    pub id: &'static str,\n"
           "    pub graphbox: [f32; 6],\n"
           "    pub basebox: [f64; 6],\n"
           "    pub set: &'static str,\n"
           "    pub full: i32,\n"
           "    pub dump: &'static str,\n"
           "    pub hash: u64,\n"
           "}\n\n"
           "pub const CASES: &[NativeCase] = &[\n" );
cases:
   for( i = 0; i < NCASE; i++ ) {
      const struct native_case *c = cases + i;
      AstObject *obj = make_frame( c->id );
      AstPlot3D *p = astPlot3D( obj, c->g, c->b, " " );
      if( *c->set ) astSet( p, "%s", c->set );
      if( !astOK ) { fprintf( stderr, "case %d (%s) failed\n", i, c->id ); return 1; }
      for( k = 0; k < 3; k++ ) {
         char *d = dump( (AstObject *) p, fulls[ k ] );
         if( !astOK ) { fprintf( stderr, "case %d (%s) dump failed\n", i, c->id ); return 1; }
         if( text_mode ) {
            printf( "== %d %d\n%s", i, fulls[ k ], d );
            free( d );
            continue;
         }
         printf( "    NativeCase {\n        id: " ); rstr( c->id );
         printf( ",\n        graphbox: [" );
         for( j = 0; j < 6; j++ ) { if( j ) printf( ", " ); flit( c->g[ j ] ); }
         printf( "],\n        basebox: [" );
         for( j = 0; j < 6; j++ ) { if( j ) printf( ", " ); flit( c->b[ j ] ); }
         printf( "],\n        set: " ); rstr( c->set );
         printf( ",\n        full: %d,\n        dump: ", fulls[ k ] );
         rstr( fulls[ k ] == 1 ? "" : d );
         printf( ",\n        hash: 0x%016llx,\n    },\n", (unsigned long long) fnv1a( d ) );
         free( d );
      }
      p = astAnnul( p );
      if( obj ) obj = astAnnul( obj );
   }
   if( !text_mode ) printf( "];\n" );
   return astOK ? 0 : 1;
}
