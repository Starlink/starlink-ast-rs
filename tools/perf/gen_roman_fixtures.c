/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* Write the Mappings of the Roman benchmark, as C's own Native dumps.

     gen_roman_fixtures <output directory>

   Built by tools/perf/build_c_engine.sh (bench variant). The Mappings and
   their constants are those of perf/bench_transform.c in the C library,
   which times them over random inputs for the Roman Space Telescope's WCS;
   `ast-bench roman` loads these dumps into both engines and repeats that
   benchmark. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include "ast.h"

static FILE *sink_fp;
static void sink( const char *line ) { fprintf( sink_fp, "%s\n", line ); }

/* The columns of each table are coefficient, output, power of x, power of y. */

/* Degree-2 2-D PolyMap (Roman WCS SIP-like distortion, 10 terms). */
static const double POLY2_COEFF_F[ 10*4 ] = {
     0.11034133, 1, 1, 0,
    -3.0e-8,     1, 2, 0,
     3.4168e-4,  1, 0, 1,
    -1.0e-8,     1, 0, 2,
     1.4e-7,     1, 1, 1,
     3.1436e-4,  2, 1, 0,
     7.0e-8,     2, 2, 0,
     0.10828278, 2, 0, 1,
     2.1e-7,     2, 0, 2,
    -2.0e-8,     2, 1, 1,
};

/* Degree-5 2-D PolyMap: every term up to total degree 5. */
static const double POLY5_COEFF_F[ 42*4 ] = {
    -2.1e-3,     1, 0, 0,
     0.11034133, 1, 1, 0,
     3.4168e-4,  1, 0, 1,
    -3.0e-8,     1, 2, 0,
     1.4e-7,     1, 1, 1,
    -1.0e-8,     1, 0, 2,
     2.1e-11,    1, 3, 0,
    -1.3e-11,    1, 2, 1,
     8.0e-12,    1, 1, 2,
    -4.0e-12,    1, 0, 3,
     5.0e-15,    1, 4, 0,
    -2.0e-15,    1, 3, 1,
     3.0e-15,    1, 2, 2,
     1.0e-15,    1, 1, 3,
    -6.0e-15,    1, 0, 4,
     2.0e-18,    1, 5, 0,
    -1.0e-18,    1, 4, 1,
     7.0e-19,    1, 3, 2,
    -3.0e-19,    1, 2, 3,
     1.5e-18,    1, 1, 4,
    -9.0e-19,    1, 0, 5,
     1.3e-3,     2, 0, 0,
     3.1436e-4,  2, 1, 0,
     0.10828278, 2, 0, 1,
     7.0e-8,     2, 2, 0,
    -2.0e-8,     2, 1, 1,
     2.1e-7,     2, 0, 2,
    -9.0e-12,    2, 3, 0,
     1.7e-11,    2, 2, 1,
    -5.0e-12,    2, 1, 2,
     2.4e-11,    2, 0, 3,
    -3.0e-15,    2, 4, 0,
     4.0e-15,    2, 3, 1,
    -1.0e-15,    2, 2, 2,
     2.0e-15,    2, 1, 3,
     5.0e-15,    2, 0, 4,
    -1.2e-18,    2, 5, 0,
     8.0e-19,    2, 4, 1,
     2.5e-18,    2, 3, 2,
    -6.0e-19,    2, 2, 3,
     1.0e-18,    2, 1, 4,
    -2.0e-18,    2, 0, 5,
};

/* Degree-1 2-D PolyMap (Roman WCS linear transform, 4 terms). */
static const double POLY1_COEFF_F[ 4*4 ] = {
    -0.5,       1, 1, 0,
    -0.8660254, 1, 0, 1,
    -0.8660254, 2, 1, 0,
     0.5,       2, 0, 1,
};

/* Degree-3 2-D ChebyMap over the image (12 terms). */
static const double CHEBY3_COEFF_F[ 12*4 ] = {
    -1024.0,    1, 1, 0,
    -1773.6,    1, 0, 1,
     0.9,       1, 2, 0,
    -0.4,       1, 1, 1,
     0.3,       1, 0, 2,
     0.05,      1, 3, 0,
    -1773.6,    2, 1, 0,
     1024.0,    2, 0, 1,
    -0.7,       2, 2, 0,
     0.2,       2, 1, 1,
     0.6,       2, 0, 2,
    -0.04,      2, 0, 3,
};
static const double CHEBY3_LBND[ 2 ] = { -2048.0, -2048.0 };
static const double CHEBY3_UBND[ 2 ] = { 2048.0, 2048.0 };

static const double DIAG2X2[ 2 ] = { 2.0, 0.5 };
static const double ROT2X2[ 4 ] = { -0.5, -0.8660254, -0.8660254, 0.5 };

/* 30 degrees about z after 20 degrees about y. */
static const double ROT3X3[ 9 ] = {
     0.81379768, -0.50000000,  0.29619813,
     0.46984631,  0.86602540,  0.17101007,
    -0.34202014,  0.00000000,  0.93969262
};

static AstMapping *sphmap( void ) { return (AstMapping *) astSphMap( "UnitRadius=1" ); }
static AstMapping *poly2( void ) {
   return (AstMapping *) astPolyMap( 2, 2, 10, POLY2_COEFF_F, 0, NULL, " " );
}
static AstMapping *poly5( void ) {
   return (AstMapping *) astPolyMap( 2, 2, 42, POLY5_COEFF_F, 0, NULL, " " );
}
static AstMapping *poly1( void ) {
   return (AstMapping *) astPolyMap( 2, 2, 4, POLY1_COEFF_F, 0, NULL, " " );
}
static AstMapping *matdiag2( void ) {
   return (AstMapping *) astMatrixMap( 2, 2, 1, DIAG2X2, " " );
}
static AstMapping *matfull2( void ) {
   return (AstMapping *) astMatrixMap( 2, 2, 0, ROT2X2, " " );
}
static AstMapping *matfull3( void ) {
   return (AstMapping *) astMatrixMap( 3, 3, 0, ROT3X3, " " );
}
static AstMapping *cheby3( void ) {
   return (AstMapping *) astChebyMap( 2, 2, 12, CHEBY3_COEFF_F, 0, NULL,
                                      CHEBY3_LBND, CHEBY3_UBND, NULL, NULL, " " );
}
/* matfull2, poly5 and matfull2 in series, not simplified. */
static AstMapping *pipeline( void ) {
   AstCmpMap *first = astCmpMap( matfull2(), poly5(), 1, " " );
   return (AstMapping *) astCmpMap( first, matfull2(), 1, " " );
}

/* A cubic SplineMap of 30 by 30 coefficients over the image, which displaces
   a position by a few pixels. The knots are evenly spaced, with those at each
   end coincident, and the coefficients are rounded to be the same on every
   platform. */
#define IMAGE_HALF 2048.0
#define SPLINE_N 30
#define SPLINE_K 4
static AstMapping *spline4( void ) {
   static double cu[ SPLINE_N*SPLINE_N ];
   static double cv[ SPLINE_N*SPLINE_N ];
   double t[ SPLINE_N + SPLINE_K ];
   double g[ SPLINE_N ];
   for( int i = 0; i < SPLINE_N + SPLINE_K; i++ ) {
      int j = i - SPLINE_K + 1;
      if( j < 0 ) j = 0;
      if( j > SPLINE_N - SPLINE_K + 1 ) j = SPLINE_N - SPLINE_K + 1;
      t[ i ] = IMAGE_HALF*( 2.0*j/( SPLINE_N - SPLINE_K + 1 ) - 1.0 );
   }
   for( int i = 0; i < SPLINE_N; i++ ) {
      g[ i ] = ( t[ i + 1 ] + t[ i + 2 ] + t[ i + 3 ] )/3.0;
   }
   for( int i = 0; i < SPLINE_N; i++ ) {
      for( int j = 0; j < SPLINE_N; j++ ) {
         double a = g[ i ]/IMAGE_HALF;
         double b = g[ j ]/IMAGE_HALF;
         cu[ j + SPLINE_N*i ] = (float)( g[ i ] + 5.0*sin( 2.0*a + 1.5*b ) );
         cv[ j + SPLINE_N*i ] = (float)( g[ j ] + 5.0*cos( 1.2*a - 2.2*b ) );
      }
   }
   return (AstMapping *) astSplineMap( SPLINE_K, SPLINE_K, SPLINE_N, SPLINE_N,
                                       t, t, cu, cv, " " );
}

static const struct { const char *name; AstMapping *(* build)( void ); } FIXTURES[] = {
   { "sphmap.map", sphmap },
   { "poly2.map", poly2 },
   { "poly1.map", poly1 },
   { "poly5.map", poly5 },
   { "cheby3.map", cheby3 },
   { "matdiag2.map", matdiag2 },
   { "matfull2.map", matfull2 },
   { "matfull3.map", matfull3 },
   { "pipe.map", pipeline },
   { "spline4.map", spline4 },
};

int main( int argc, char **argv ) {
   char path[ 4096 ];
   if( argc != 2 ) {
      fprintf( stderr, "usage: %s <output directory>\n", argv[ 0 ] );
      return 2;
   }
   for( size_t f = 0; f < sizeof FIXTURES/sizeof FIXTURES[ 0 ]; f++ ) {
      astBegin;
      AstMapping *map = FIXTURES[ f ].build();
      if( !astOK || !map ) {
         fprintf( stderr, "%s: construction failed\n", FIXTURES[ f ].name );
         return 1;
      }
      snprintf( path, sizeof path, "%s/%s", argv[ 1 ], FIXTURES[ f ].name );
      sink_fp = fopen( path, "w" );
      if( !sink_fp ) { perror( path ); return 1; }
      AstChannel *ch = astChannel( NULL, sink, " " );
      if( astWrite( ch, map ) != 1 || !astOK ) {
         fprintf( stderr, "%s: write failed\n", FIXTURES[ f ].name );
         return 1;
      }
      fclose( sink_fp );
      astEnd;
   }
   printf( "wrote %zu fixtures\n", sizeof FIXTURES/sizeof FIXTURES[ 0 ] );
   return 0;
}
