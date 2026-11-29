/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* cmpframe_mapping_probe -- capture how C uses a CmpFrame holding a Region
 * as a Mapping when it is a FrameSet's current Frame: the FrameSet's Native
 * dump, astGetMapping from the base to the current Frame (frameset.c Span),
 * where that Mapping takes four positions forward and inverse (astTranN),
 * and what astSimplify, astMapSplit and astRemoveRegions make of it.
 *
 * Each case's FrameSet has a GRID base Frame, a ZoomMap (factor 2) to a MID
 * Frame, and a UnitMap from MID to the CmpFrame. through_node adds a further
 * Frame beyond the CmpFrame, so that the path passes through the CmpFrame's
 * node without ending on it; set_attribute sets the FrameSet's Domain, which
 * is the CmpFrame's, and records the dump before and after. Every dump is
 * the one a default Channel (Comment true, Full 0) writes. astMapSplit is
 * called through the public interface, which counts axes from 1; the axes
 * are printed counted from 0, as the protected astMapSplit takes them.
 * Each split Mapping C returns also takes the case's four positions:
 * forward from the positions' coordinates on the split's input axes, and
 * inverse from the same positions' coordinates on its output axes.
 *
 * Each case also records the CmpFrame itself taking the same four positions
 * forward and inverse, and astRate of the CmpFrame for every pair of axes
 * at the first position that it transforms to no bad value.
 *
 * frameset_box is a CmpFrame whose first component is a FrameSet, which
 * transforms as its Mapping from its base to its current Frame (frameset.c
 * Transform).
 *
 * PLAIN_FRAME_IN_MAP_SLOT is a FrameSet whose second link has a plain Frame
 * as its Mapping, which C accepts (frame.c Transform uses a UnitMap).
 *
 * FRAMESET_IN_CMPMAP is a parallel CmpMap of a FrameSet holding a ZoomMap
 * and a 1-D Box, which holds the FrameSet's Mapping in place of the FrameSet
 * (cmpmap.c astInitCmpMap), and FRAMESET_IN_CMPMAP_WITHOUT_REGIONS what
 * astRemoveRegions makes of it. FRAMESET_IN_TRANMAP is a TranMap whose
 * forward transformation is that FrameSet's and whose inverse is the Box's;
 * a TranMap keeps a FrameSet component as it is, and its RemoveRegions
 * (FRAMESET_IN_TRANMAP_WITHOUT_REGIONS) replaces each component that is a
 * Frame, the FrameSet included, by a UnitMap.
 *
 * REPORT_SET is a FrameSet whose current Frame is a CmpFrame with the
 * Mapping attribute Report set. It is set on the Frame the FrameSet holds,
 * since astAddFrame stores a copy and a copy has Report cleared (mapping.c
 * Copy).
 *
 * Prints Rust source for
 * crates/starlink-ast/tests/cmpframe_mapping_oracle/cases.rs:
 *
 *   ./cmpframe_mapping_probe > ../../crates/starlink-ast/tests/cmpframe_mapping_oracle/cases.rs
 *
 * Build and run from reference/starlink-ast/build (configured with
 * -DCMAKE_C_FLAGS=-ffp-contract=off):
 *
 *   cc -ffp-contract=off ../../../tools/oracle_fixtures/cmpframe_mapping_probe.c -I. \
 *      -L. -last -last_pal -last_cminpack -last_grf_2.0 -last_grf_3.2 -last_grf_5.6 -last_grf3d \
 *      -Wl,-force_load,libast_err.a -lm \
 *      -Wl,-rpath,$PWD -o ../../../tools/oracle_fixtures/cmpframe_mapping_probe
 *   ../../../tools/oracle_fixtures/cmpframe_mapping_probe > ...
 *
 * On Linux, load the error library with
 * -Wl,--whole-archive libast_err.a -Wl,--no-whole-archive and add -lyaml.
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ast.h"

#define NPOINT 4
#define MAXAXES 3

static char *text;
static size_t ntext;

static void sink( const char *line ) {
   size_t n = strlen( line );
   text = realloc( text, ntext + n + 2 );
   memcpy( text + ntext, line, n );
   ntext += n;
   text[ ntext++ ] = '\n';
   text[ ntext ] = 0;
}

/* The dump a default Channel writes, in a buffer the caller frees. */
static char *dump( AstObject *obj ) {
   AstChannel *ch = astChannel( NULL, sink, " " );
   text = NULL;
   ntext = 0;
   astWrite( ch, obj );
   ch = astAnnul( ch );
   return text;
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

/* A dump printed as a string literal, and freed. */
static void rdump( AstObject *obj ) {
   char *d = dump( obj );
   rstr( d );
   free( d );
}

/* Points in [point][axis] order, printed one slice per point. */
static void points( int naxes, double p[ NPOINT ][ MAXAXES ] ) {
   int i, j;
   printf( "&[\n" );
   for( i = 0; i < NPOINT; i++ ) {
      printf( "            &[" );
      for( j = 0; j < naxes; j++ ) {
         if( j ) printf( ", " );
         flit( p[ i ][ j ] );
      }
      printf( "],\n" );
   }
   printf( "        ]" );
}

/* Transform the points, with nin coordinates each, through map, forward or
   inverse, to points with nout coordinates, in [point][axis] order. */
static void tran_n( AstMapping *map, int nin, double in[ NPOINT ][ MAXAXES ],
                    int forward, int nout, double out[ NPOINT ][ MAXAXES ] ) {
   double cin[ MAXAXES ][ NPOINT ], cout[ MAXAXES ][ NPOINT ];
   int i, j;
   for( i = 0; i < NPOINT; i++ ) {
      for( j = 0; j < nin; j++ ) cin[ j ][ i ] = in[ i ][ j ];
   }
   astTranN( map, NPOINT, nin, NPOINT, (const double *) cin, forward, nout,
             NPOINT, (double *) cout );
   for( i = 0; i < NPOINT; i++ ) {
      for( j = 0; j < nout; j++ ) out[ i ][ j ] = cout[ j ][ i ];
   }
}

/* Transform the points through map, which has naxes inputs and outputs. */
static void tran( AstMapping *map, int naxes, double in[ NPOINT ][ MAXAXES ],
                  int forward, double out[ NPOINT ][ MAXAXES ] ) {
   tran_n( map, naxes, in, forward, naxes, out );
}

/* The coordinates of the points on the n 0-based axes given. */
static void pick( double pts[ NPOINT ][ MAXAXES ], int n, const int *axes,
                  double out[ NPOINT ][ MAXAXES ] ) {
   int i, j;
   for( i = 0; i < NPOINT; i++ ) {
      for( j = 0; j < n; j++ ) out[ i ][ j ] = pts[ i ][ axes[ j ] ];
   }
}

/* The axis subsets astMapSplit is tried on, 0-based, ended by -1. */
static const int subsets2[][ MAXAXES + 1 ] = {
   { 0, -1 }, { 1, -1 }, { 0, 1, -1 },
};
static const int subsets3[][ MAXAXES + 1 ] = {
   { 0, -1 }, { 1, -1 }, { 2, -1 }, { 0, 1, -1 }, { 0, 2, -1 }, { 1, 2, -1 },
   { 0, 1, 2, -1 },
};

static void splits( AstMapping *map, int naxes, double pts[ NPOINT ][ MAXAXES ] ) {
   const int (*subsets)[ MAXAXES + 1 ] = naxes == 3 ? subsets3 : subsets2;
   size_t nsub = naxes == 3 ? sizeof( subsets3 ) / sizeof( subsets3[ 0 ] )
                            : sizeof( subsets2 ) / sizeof( subsets2[ 0 ] );
   size_t isub;
   printf( "&[\n" );
   for( isub = 0; isub < nsub; isub++ ) {
      int in[ MAXAXES ], out[ MAXAXES ], nin = 0, i;
      AstMapping *split = NULL;
      for( nin = 0; subsets[ isub ][ nin ] >= 0; nin++ ) {
         in[ nin ] = subsets[ isub ][ nin ] + 1;
      }
      astMapSplit( map, nin, in, out, &split );
      printf( "            Split {\n                in_axes: &[" );
      for( i = 0; i < nin; i++ ) printf( "%s%d", i ? ", " : "", in[ i ] - 1 );
      printf( "],\n                out_axes: " );
      if( split ) {
         int nout = astGetI( split, "Nout" );
         int in0[ MAXAXES ], out0[ MAXAXES ];
         double p[ NPOINT ][ MAXAXES ], t[ NPOINT ][ MAXAXES ];
         for( i = 0; i < nin; i++ ) in0[ i ] = in[ i ] - 1;
         for( i = 0; i < nout; i++ ) out0[ i ] = out[ i ] - 1;
         printf( "Some(&[" );
         for( i = 0; i < nout; i++ ) printf( "%s%d", i ? ", " : "", out0[ i ] );
         printf( "]),\n                mapping: Some(" );
         rdump( (AstObject *) split );
         printf( "),\n                forward: " );
         pick( pts, nin, in0, p );
         tran_n( split, nin, p, 1, nout, t );
         points( nout, t );
         printf( ",\n                inverse: " );
         pick( pts, nout, out0, p );
         tran_n( split, nout, p, 0, nin, t );
         points( nin, t );
         printf( ",\n" );
         split = astAnnul( split );
      } else {
         printf( "None,\n                mapping: None,\n"
                 "                forward: &[],\n                inverse: &[],\n" );
      }
      printf( "            },\n" );
   }
   printf( "        ]" );
}

/* A 1-D Box from lo to hi on a 1-D Frame of the given Domain. */
static AstFrame *box1( const char *domain, double lo, double hi ) {
   AstFrame *fr = astFrame( 1, "Domain=%s", domain );
   double lbnd[ 1 ], ubnd[ 1 ];
   AstBox *box;
   lbnd[ 0 ] = lo;
   ubnd[ 0 ] = hi;
   box = astBox( fr, 1, lbnd, ubnd, NULL, " " );
   fr = astAnnul( fr );
   return (AstFrame *) box;
}

/* A GRID base, a ZoomMap (factor 2) to MID, then a UnitMap to current. */
static AstFrameSet *frameset( AstFrame *current ) {
   int naxes = astGetI( current, "Naxes" );
   AstFrameSet *fs = astFrameSet( astFrame( naxes, "Domain=GRID" ), " " );
   astAddFrame( fs, AST__BASE, astZoomMap( naxes, 2.0, " " ),
                astFrame( naxes, "Domain=MID" ) );
   astAddFrame( fs, AST__CURRENT, astUnitMap( naxes, " " ), current );
   return fs;
}

/* A 1-D FrameSet: a GRID base, a ZoomMap (factor 2) to an F Frame. */
static AstFrame *zoom_frameset( void ) {
   AstFrameSet *fs = astFrameSet( astFrame( 1, "Domain=GRID" ), " " );
   astAddFrame( fs, AST__BASE, astZoomMap( 1, 2.0, " " ), astFrame( 1, "Domain=F" ) );
   return (AstFrame *) fs;
}

static AstFrame *frame_box_cmpframe( void ) {
   return (AstFrame *) astCmpFrame( astFrame( 1, "Domain=A" ),
                                    box1( "B", 0.0, 1.0 ), " " );
}

/* astRate of the CmpFrame cf, for every pair of axes, at the first of the
   points it transforms to no bad value forward. */
static void rates( AstFrame *cf, int naxes, double pts[ NPOINT ][ MAXAXES ],
                   double fwd[ NPOINT ][ MAXAXES ] ) {
   int i, j, ax1, ax2, at = -1;
   for( i = 0; i < NPOINT && at < 0; i++ ) {
      int good = 1;
      for( j = 0; j < naxes; j++ ) {
         if( pts[ i ][ j ] == AST__BAD || fwd[ i ][ j ] == AST__BAD ) good = 0;
      }
      if( good ) at = i;
   }
   if( at < 0 ) {
      fprintf( stderr, "no point the CmpFrame keeps\n" );
      exit( 1 );
   }
   printf( ",\n        rate_at: %d,\n        rate: &[\n", at );
   for( ax1 = 1; ax1 <= naxes; ax1++ ) {
      printf( "            &[" );
      for( ax2 = 1; ax2 <= naxes; ax2++ ) {
         if( ax2 > 1 ) printf( ", " );
         flit( astRate( cf, pts[ at ], ax1, ax2 ) );
      }
      printf( "],\n" );
   }
   printf( "        ]" );
}

/* Print one case. before is the FrameSet's dump before any change, or
   NULL; the rest describes fs as it is. Frame 3 of fs is the CmpFrame. */
static void print_case( const char *name, AstFrameSet *fs, char *before,
                        double pts[ NPOINT ][ MAXAXES ] ) {
   AstMapping *map = astGetMapping( fs, AST__BASE, AST__CURRENT );
   AstFrame *cf = astGetFrame( fs, 3 );
   AstMapping *simp, *noreg;
   int naxes = astGetI( map, "Nin" );
   double fwd[ NPOINT ][ MAXAXES ], inv[ NPOINT ][ MAXAXES ];

   printf( "    Case {\n        name: " );
   rstr( name );
   printf( ",\n        naxes: %d,\n        frameset: ", naxes );
   if( before ) {
      rstr( before );
      printf( ",\n        frameset_after: " );
      rdump( (AstObject *) fs );
   } else {
      rdump( (AstObject *) fs );
      printf( ",\n        frameset_after: \"\"" );
   }
   printf( ",\n        mapping: " );
   rdump( (AstObject *) map );

   tran( map, naxes, pts, 1, fwd );
   tran( map, naxes, pts, 0, inv );
   printf( ",\n        points: " );
   points( naxes, pts );
   printf( ",\n        forward: " );
   points( naxes, fwd );
   printf( ",\n        inverse: " );
   points( naxes, inv );

   tran( (AstMapping *) cf, naxes, pts, 1, fwd );
   tran( (AstMapping *) cf, naxes, pts, 0, inv );
   printf( ",\n        direct_forward: " );
   points( naxes, fwd );
   printf( ",\n        direct_inverse: " );
   points( naxes, inv );
   rates( cf, naxes, pts, fwd );

   simp = astSimplify( map );
   printf( ",\n        simplified: " );
   rdump( (AstObject *) simp );
   simp = astAnnul( simp );

   printf( ",\n        splits: " );
   splits( map, naxes, pts );

   noreg = astRemoveRegions( map );
   printf( ",\n        without_regions: " );
   rdump( (AstObject *) noreg );
   noreg = astAnnul( noreg );
   printf( ",\n    },\n" );

   map = astAnnul( map );
   cf = astAnnul( cf );
   if( !astOK ) {
      fprintf( stderr, "case %s failed with status %d\n", name, astStatus );
      exit( 1 );
   }
}

int main( void ) {
   AstFrameSet *fs;
   AstFrame *cf;
   AstMapping *map, *noreg;
   char *before;
   int perm[ 2 ] = { 2, 1 };

   /* Positions on the GRID Frame for the forward transformation and on the
      current Frame for the inverse; the ZoomMap doubles GRID coordinates.
      Each Box axis has values inside the Box both ways, inside one way
      only, and outside both ways, and one point has a bad coordinate. */
   double pts_frame_box[ NPOINT ][ MAXAXES ] = {
      { 1.0, 0.25 }, { 2.0, 0.75 }, { -1.0, 3.0 }, { 0.5, AST__BAD },
   };
   double pts_box_box[ NPOINT ][ MAXAXES ] = {
      { 0.25, 7.0 }, { 0.75, 15.0 }, { 3.0, 7.0 }, { AST__BAD, 15.0 },
   };
   double pts_box_frame_permuted[ NPOINT ][ MAXAXES ] = {
      { 1.0, 0.25 }, { 2.0, 0.75 }, { -1.0, 3.0 }, { AST__BAD, 0.25 },
   };
   double pts_cmp_in_cmp[ NPOINT ][ MAXAXES ] = {
      { 4.0, 1.0, 0.25 }, { 5.0, 2.0, 0.75 }, { 6.0, -1.0, 3.0 },
      { 7.0, AST__BAD, 0.25 },
   };
   double pts_through_node[ NPOINT ][ MAXAXES ] = {
      { 1.0, 0.1 }, { 2.0, 0.25 }, { -1.0, 4.5 }, { 0.5, AST__BAD },
   };

   astBegin;
   printf( "// Generated by tools/oracle_fixtures/cmpframe_mapping_probe.c.\n"
           "// Do not edit.\n\n"
           "// Each value is printed with 17 digits so that it reads back exactly.\n"
           "#![allow(clippy::excessive_precision)]\n\n"
           "use starlink_ast::constants::BAD_VALUE as BAD;\n\n"
           "/// A FrameSet whose current Frame is a CmpFrame holding a Region, and\n"
           "/// what C does with the Mapping from its base to its current Frame.\n"
           "/// Points are one slice per position, forward from the base Frame\n"
           "/// and inverse from the current Frame. `direct_forward` and\n"
           "/// `direct_inverse` are the CmpFrame's own transformation of the\n"
           "/// points, and `rate[ax1 - 1][ax2 - 1]` its astRate at point\n"
           "/// `rate_at`.\n"
           "pub struct Case {\n"
           "    pub name: &'static str,\n"
           "    pub naxes: usize,\n"
           "    pub frameset: &'static str,\n"
           "    pub frameset_after: &'static str,\n"
           "    pub mapping: &'static str,\n"
           "    pub points: &'static [&'static [f64]],\n"
           "    pub forward: &'static [&'static [f64]],\n"
           "    pub inverse: &'static [&'static [f64]],\n"
           "    pub direct_forward: &'static [&'static [f64]],\n"
           "    pub direct_inverse: &'static [&'static [f64]],\n"
           "    pub rate_at: usize,\n"
           "    pub rate: &'static [&'static [f64]],\n"
           "    pub simplified: &'static str,\n"
           "    pub splits: &'static [Split],\n"
           "    pub without_regions: &'static str,\n"
           "}\n\n"
           "/// astMapSplit of a case's Mapping on the 0-based inputs `in_axes`:\n"
           "/// the 0-based outputs and the split Mapping's dump, or `None`, and the\n"
           "/// split Mapping's transformation of the case's points: forward from\n"
           "/// their coordinates on `in_axes`, inverse from their coordinates on\n"
           "/// the outputs, one slice per point; empty when there is no split.\n"
           "pub struct Split {\n"
           "    pub in_axes: &'static [usize],\n"
           "    pub out_axes: Option<&'static [usize]>,\n"
           "    pub mapping: Option<&'static str>,\n"
           "    pub forward: &'static [&'static [f64]],\n"
           "    pub inverse: &'static [&'static [f64]],\n"
           "}\n\n"
           "pub const CASES: &[Case] = &[\n" );

   fs = frameset( frame_box_cmpframe() );
   print_case( "frame_box", fs, NULL, pts_frame_box );
   fs = astAnnul( fs );

   fs = frameset( (AstFrame *) astCmpFrame( box1( "A", 0.0, 1.0 ),
                                            box1( "B", 10.0, 20.0 ), " " ) );
   print_case( "box_box", fs, NULL, pts_box_box );
   fs = astAnnul( fs );

   cf = (AstFrame *) astCmpFrame( box1( "B", 0.0, 1.0 ), astFrame( 1, "Domain=A" ),
                                  " " );
   astPermAxes( cf, perm );
   fs = frameset( cf );
   print_case( "box_frame_permuted", fs, NULL, pts_box_frame_permuted );
   fs = astAnnul( fs );

   fs = frameset( (AstFrame *) astCmpFrame( astFrame( 1, "Domain=C" ),
                                            frame_box_cmpframe(), " " ) );
   print_case( "cmp_in_cmp", fs, NULL, pts_cmp_in_cmp );
   fs = astAnnul( fs );

   fs = frameset( frame_box_cmpframe() );
   astAddFrame( fs, AST__CURRENT, astZoomMap( 2, 3.0, " " ),
                astFrame( 2, "Domain=TOP" ) );
   print_case( "through_node", fs, NULL, pts_through_node );
   fs = astAnnul( fs );

   fs = frameset( frame_box_cmpframe() );
   before = dump( (AstObject *) fs );
   astSetC( fs, "Domain", "CHANGED" );
   print_case( "set_attribute", fs, before, pts_frame_box );
   free( before );
   fs = astAnnul( fs );

   fs = frameset( (AstFrame *) astCmpFrame( zoom_frameset(), box1( "B", 0.0, 1.0 ),
                                            " " ) );
   print_case( "frameset_box", fs, NULL, pts_frame_box );
   fs = astAnnul( fs );

   printf( "];\n\n"
           "/// A FrameSet C writes with a plain Frame as the Mapping of a link.\n"
           "pub const PLAIN_FRAME_IN_MAP_SLOT: &str = " );
   fs = astFrameSet( astFrame( 2, "Domain=GRID" ), " " );
   astAddFrame( fs, AST__BASE, astZoomMap( 2, 2.0, " " ), astFrame( 2, "Domain=MID" ) );
   astAddFrame( fs, 2, (AstMapping *) astFrame( 2, "Domain=TOP2" ),
                astFrame( 2, "Domain=TOP" ) );
   rdump( (AstObject *) fs );
   printf( ";\n" );
   fs = astAnnul( fs );

   printf( "\n/// A parallel CmpMap of a FrameSet holding a ZoomMap and a 1-D Box.\n"
           "pub const FRAMESET_IN_CMPMAP: &str = " );
   map = (AstMapping *) astCmpMap( (AstMapping *) zoom_frameset(),
                                   (AstMapping *) box1( "B", 0.0, 1.0 ), 0, " " );
   rdump( (AstObject *) map );
   printf( ";\n\n/// astRemoveRegions of FRAMESET_IN_CMPMAP.\n"
           "pub const FRAMESET_IN_CMPMAP_WITHOUT_REGIONS: &str = " );
   noreg = astRemoveRegions( map );
   rdump( (AstObject *) noreg );
   printf( ";\n" );
   noreg = astAnnul( noreg );
   map = astAnnul( map );

   printf( "\n/// A TranMap whose forward transformation is a FrameSet holding a\n"
           "/// ZoomMap and whose inverse is a 1-D Box.\n"
           "pub const FRAMESET_IN_TRANMAP: &str = " );
   map = (AstMapping *) astTranMap( (AstMapping *) zoom_frameset(),
                                    (AstMapping *) box1( "B", 0.0, 1.0 ), " " );
   rdump( (AstObject *) map );
   printf( ";\n\n/// astRemoveRegions of FRAMESET_IN_TRANMAP.\n"
           "pub const FRAMESET_IN_TRANMAP_WITHOUT_REGIONS: &str = " );
   noreg = astRemoveRegions( map );
   rdump( (AstObject *) noreg );
   printf( ";\n" );
   noreg = astAnnul( noreg );
   map = astAnnul( map );

   printf( "\n/// A FrameSet whose current Frame is a CmpFrame with Report set.\n"
           "pub const REPORT_SET: &str = " );
   fs = frameset( frame_box_cmpframe() );
   cf = astGetFrame( fs, 3 );
   astSetI( cf, "Report", 1 );
   cf = astAnnul( cf );
   rdump( (AstObject *) fs );
   printf( ";\n" );
   fs = astAnnul( fs );

   if( !astOK ) {
      fprintf( stderr, "AST reported an error, status %d\n", astStatus );
      astEnd;
      return 1;
   }
   astEnd;
   return 0;
}
