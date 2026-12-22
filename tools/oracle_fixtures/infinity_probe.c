/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* infinity_probe -- capture what the C library's Mappings give for
 * infinite coordinates and infinite terms, directly and after astSimplify.
 * Each case is a Mapping built with the public constructors, or read from
 * a Native fixture of the simplification corpus, transformed forward and
 * inverse at four points whose coordinates include both infinities. The
 * probe also captures a SplineMap inverse that transforms a point
 * differently alone and among others, astTranGrid and astQuadApprox of a
 * Mapping with an infinite output, and astMapBox of a TAN WcsMap whose
 * output is infinite at the native equator. C's astTransform leaves a NaN
 * result in place unless the AST_REPLACE_NAN environment variable is set;
 * the port's outputs never hold NaN, so a NaN is written as BAD, as is
 * AST__BAD.
 *
 * Run from tools/oracle_fixtures; prints Rust source for
 * crates/starlink-ast/tests/infinity_oracle/cases.rs:
 *
 *   ./infinity_probe > ../../crates/starlink-ast/tests/infinity_oracle/cases.rs
 */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ast.h"

#define NPOINT 4

/* Input coordinate k of point i, for up to five input axes. */
static const double INPUT[ 5 ][ NPOINT ] = {
   { INFINITY, -INFINITY, 2.0, 0.0 },
   { 1.0, 0.0, INFINITY, -INFINITY },
   { 5.0, INFINITY, -INFINITY, 0.5 },
   { 0.5, -INFINITY, 1.0, INFINITY },
   { -2.0, 3.0, INFINITY, 0.25 },
};

static void lit( double v ) {
   char buf[ 40 ];
   int prec;
   if( v == AST__BAD || isnan( v ) ) {
      printf( "BAD" );
      return;
   }
   if( isinf( v ) ) {
      printf( v > 0 ? "f64::INFINITY" : "f64::NEG_INFINITY" );
      return;
   }
   for( prec = 1; prec < 17; prec++ ) {
      sprintf( buf, "%.*g", prec, v );
      if( strtod( buf, NULL ) == v ) break;
   }
   sprintf( buf, "%.*g", prec, v );
   if( !strpbrk( buf, ".en" ) ) strcat( buf, ".0" );
   printf( "%s", buf );
}

/* Print the transformation of the input points by "map" in the direction
   "forward" as a Rust slice of output axes. */
static void transformed( AstMapping *map, int forward ) {
   int nin = forward ? astGetI( map, "Nin" ) : astGetI( map, "Nout" );
   int nout = forward ? astGetI( map, "Nout" ) : astGetI( map, "Nin" );
   double out[ 5 ][ NPOINT ];
   int i, k;
   astTranN( map, NPOINT, nin, NPOINT, (const double *) INPUT, forward, nout,
             NPOINT, (double *) out );
   printf( "&[" );
   for( k = 0; k < nout; k++ ) {
      printf( "&[" );
      for( i = 0; i < NPOINT; i++ ) {
         if( i ) printf( ", " );
         lit( out[ k ][ i ] );
      }
      printf( "]%s", k + 1 < nout ? ", " : "" );
   }
   printf( "]" );
}

static void emit( const char *name, AstMapping *map ) {
   AstMapping *simp = astSimplify( map );
   int forward;
   for( forward = 1; forward >= 0; forward-- ) {
      if( !astGetL( map, forward ? "TranForward" : "TranInverse" ) ) continue;
      printf( "    Case {\n        name: \"%s\",\n        forward: %s,\n",
              name, forward ? "true" : "false" );
      printf( "        out: " );
      transformed( map, forward );
      printf( ",\n        simplified_class: \"%s\",\n        simplified_out: ",
              astGetC( simp, "Class" ) );
      transformed( simp, forward );
      printf( ",\n    },\n" );
   }
}

/* Print the values of one axis as a Rust slice. */
static void axis( const double *v, int n ) {
   int i;
   printf( "&[" );
   for( i = 0; i < n; i++ ) {
      if( i ) printf( ", " );
      lit( v[ i ] );
   }
   printf( "]" );
}

/* The Mapping of the Native fixture "name" of the simplification corpus. */
static AstMapping *fixture( const char *name ) {
   char path[ 512 ];
   AstChannel *ch;
   AstMapping *map;
   snprintf( path, sizeof path,
             "../../crates/starlink-ast/tests/fixtures/simplify/%s", name );
   ch = astChannel( NULL, NULL, "SourceFile=%s", path );
   map = (AstMapping *) astRead( ch );
   astAnnul( ch );
   return map;
}

/* A SplineMap of two inputs, its coefficients in the SciPy order the public
   constructor takes. */
static AstMapping *spline( void ) {
   double t[ 5 ] = { -1100.0, -1100.0, 0.0, 1100.0, 1100.0 };
   double cu[ 9 ] = { -979.0, 0.0, 979.0, -1100.0, 0.0, 1100.0, -1221.0, 0.0,
                      1221.0 };
   double cv[ 9 ] = { -1039.5, -1100.0, -1160.5, 0.0, 0.0, 0.0, 1039.5,
                      1100.0, 1160.5 };
   return (AstMapping *) astSplineMap( 2, 2, 3, 3, t, t, cu, cv, " " );
}

int main( void ) {
   double shift[ 2 ] = { 1.0, -3.0 };
   double shift_inf[ 2 ] = { INFINITY, 2.0 };
   double win_in_a[ 2 ] = { 0.0, 1.0 }, win_in_b[ 2 ] = { 1.0, 3.0 };
   double win_out_a[ 2 ] = { 2.0, 0.0 }, win_out_b[ 2 ] = { 4.0, -4.0 };
   double inf_in_a[ 2 ] = { 1.0e-300, 0.0 }, inf_in_b[ 2 ] = { 2.0e-300, 1.0 };
   double inf_out_a[ 2 ] = { 0.0, 0.0 }, inf_out_b[ 2 ] = { 1.0e300, 1.0 };
   double full[ 4 ] = { 1.0, 2.0, 0.0, 3.0 };
   double diag[ 2 ] = { 2.0, -0.5 };
   double unit[ 2 ] = { 1.0, 1.0 };
   double full_inf[ 4 ] = { INFINITY, 1.0, 0.0, 1.0 };
   int swap[ 2 ] = { 2, 1 };
   int perm_in[ 2 ] = { 1, 3 }, perm_out[ 3 ] = { 1, -1, 2 };
   double perm_con[ 1 ] = { INFINITY };

   astBegin;
   printf( "// Generated by tools/oracle_fixtures/infinity_probe.c. Do not edit.\n\n"
           "use super::{BAD, Case};\n\n"
           "pub const CASES: &[Case] = &[\n" );

   emit( "unit", (AstMapping *) astUnitMap( 2, " " ) );
   emit( "zoom", (AstMapping *) astZoomMap( 2, 2.0, " " ) );
   emit( "zoom_inf", (AstMapping *) astZoomMap( 2, INFINITY, " " ) );
   emit( "shift", (AstMapping *) astShiftMap( 2, shift, " " ) );
   emit( "shift_inf", (AstMapping *) astShiftMap( 2, shift_inf, " " ) );
   emit( "win", (AstMapping *) astWinMap( 2, win_in_a, win_in_b, win_out_a,
                                          win_out_b, " " ) );
   emit( "win_inf", (AstMapping *) astWinMap( 2, inf_in_a, inf_in_b, inf_out_a,
                                              inf_out_b, " " ) );
   emit( "matrix_full", (AstMapping *) astMatrixMap( 2, 2, 0, full, " " ) );
   emit( "matrix_diag", (AstMapping *) astMatrixMap( 2, 2, 1, diag, " " ) );
   emit( "matrix_unit", (AstMapping *) astMatrixMap( 2, 2, 1, unit, " " ) );
   emit( "matrix_full_inf", (AstMapping *) astMatrixMap( 2, 2, 0, full_inf, " " ) );
   emit( "perm_swap", (AstMapping *) astPermMap( 2, swap, 2, swap, NULL, " " ) );
   emit( "perm_inf", (AstMapping *) astPermMap( 2, perm_in, 3, perm_out,
                                                perm_con, " " ) );

/* Series compositions whose simplification merges an infinite term. */
   emit( "zoom_inf_then_shift",
         (AstMapping *) astCmpMap( astZoomMap( 2, INFINITY, " " ),
                                   astShiftMap( 2, shift, " " ), 1, " " ) );
   emit( "shift_inf_then_zoom",
         (AstMapping *) astCmpMap( astShiftMap( 2, shift_inf, " " ),
                                   astZoomMap( 2, 2.0, " " ), 1, " " ) );
   emit( "perm_inf_then_zoom",
         (AstMapping *) astCmpMap( astPermMap( 2, perm_in, 3, perm_out,
                                               perm_con, " " ),
                                   astZoomMap( 3, 2.0, " " ), 1, " " ) );
   emit( "win_then_shift_inf",
         (AstMapping *) astCmpMap( astWinMap( 2, win_in_a, win_in_b, win_out_a,
                                              win_out_b, " " ),
                                   astShiftMap( 2, shift_inf, " " ), 1, " " ) );

/* The other classes: projections, spherical, celestial, time, spectral,
   distortion and look-up Mappings, and UnitNormMaps of four and three
   coordinates with an infinite center. */
   {
      double bepoch[ 1 ] = { 1950.0 };
      double mjd[ 2 ] = { 0.0, 0.0 };
      double pcdcen[ 2 ] = { 0.5, -0.5 };
      double lut[ 4 ] = { 1.0, 2.0, 4.0, 8.0 };
      double centre[ 4 ] = { INFINITY, 0.0, 1.0, 0.0 };
      double centre3[ 3 ] = { INFINITY, 1.0, 5.0 };
      AstSlaMap *sla;
      AstTimeMap *time;
      AstSpecMap *spec;

      emit( "wcs_tan", (AstMapping *) astWcsMap( 2, AST__TAN, 1, 2, " " ) );
      emit( "wcs_car", (AstMapping *) astWcsMap( 2, AST__CAR, 1, 2, " " ) );
      emit( "wcs_cea", (AstMapping *) astWcsMap( 2, AST__CEA, 1, 2, " " ) );
      emit( "sph", (AstMapping *) astSphMap( " " ) );
      sla = astSlaMap( 0, " " );
      astSlaAdd( sla, "FK45Z", 1, bepoch );
      emit( "sla_fk45z", (AstMapping *) sla );
      time = astTimeMap( 0, " " );
      astTimeAdd( time, "MJDTOJD", 2, mjd );
      emit( "time_mjdtojd", (AstMapping *) time );
      emit( "pcd", (AstMapping *) astPcdMap( 2.0e-3, pcdcen, " " ) );
      emit( "grism", (AstMapping *) astGrismMap( "GrismNR=1.2,GrismNRP=0.01,"
                                                 "GrismWaveR=5.0e-7,"
                                                 "GrismAlpha=0.1,GrismG=1000.0,"
                                                 "GrismM=1,GrismEps=0.05,"
                                                 "GrismTheta=0.2" ) );
      emit( "lut", (AstMapping *) astLutMap( 4, lut, 1.0, 1.0, " " ) );
      spec = astSpecMap( 1, 0, " " );
      astSpecAdd( spec, "FRTOWV", 0, NULL );
      emit( "spec_frtowv", (AstMapping *) spec );
      emit( "dss_zoom", fixture( "dssmap_zoom_no_merge.map" ) );
      emit( "spline", spline() );
      emit( "unitnorm_4_inf_centre", (AstMapping *) astUnitNormMap( 4, centre, " " ) );
      emit( "unitnorm_3_inf_centre", (AstMapping *) astUnitNormMap( 3, centre3, " " ) );
   }

   printf( "];\n" );

/* The SplineMap's inverse transforms each point alone, then the four
   together, the alone results first. */
   {
      AstMapping *map = spline();
      double in[ 2 ][ NPOINT ], out[ 2 ][ NPOINT ], one_in[ 2 ], one_out[ 2 ];
      double alone[ 2 ][ NPOINT ];
      int i, k;
      for( k = 0; k < 2; k++ ) {
         for( i = 0; i < NPOINT; i++ ) in[ k ][ i ] = INPUT[ k ][ i ];
      }
      for( i = 0; i < NPOINT; i++ ) {
         one_in[ 0 ] = in[ 0 ][ i ];
         one_in[ 1 ] = in[ 1 ][ i ];
         astTranN( map, 1, 2, 1, one_in, 0, 2, 1, one_out );
         alone[ 0 ][ i ] = one_out[ 0 ];
         alone[ 1 ][ i ] = one_out[ 1 ];
      }
      astTranN( map, NPOINT, 2, NPOINT, (const double *) in, 0, 2, NPOINT,
                (double *) out );
      printf( "\n/// The SplineMap's inverse of each point alone.\n"
              "pub const SPLINE_INVERSE_ALONE: &[&[f64]] = &[" );
      axis( alone[ 0 ], NPOINT );
      printf( ", " );
      axis( alone[ 1 ], NPOINT );
      printf( "];\n\n/// The SplineMap's inverse of the points together.\n"
              "pub const SPLINE_INVERSE_TOGETHER: &[&[f64]] = &[" );
      axis( out[ 0 ], NPOINT );
      printf( ", " );
      axis( out[ 1 ], NPOINT );
      printf( "];\n" );
   }

/* astTranGrid and astQuadApprox of a ShiftMap whose first shift is
   infinite. */
   {
      double sh[ 2 ] = { INFINITY, 1.0 };
      double lb[ 2 ] = { 0.0, 0.0 }, ub[ 2 ] = { 2.0, 3.0 };
      AstDim lbi[ 2 ] = { 1, 1 }, ubi[ 2 ] = { 2, 3 };
      double fit[ 12 ], rms, grid[ 2 ][ 6 ];
      int ok;
      AstMapping *map = (AstMapping *) astShiftMap( 2, sh, " " );
      astTranGrid8( map, 2, lbi, ubi, 0.0, 100, 1, 2, 6, (double *) grid );
      printf( "\n/// astTranGrid of the ShiftMap over [1, 2] x [1, 3].\n"
              "pub const SHIFT_INF_GRID: &[&[f64]] = &[" );
      axis( grid[ 0 ], 6 );
      printf( ", " );
      axis( grid[ 1 ], 6 );
      printf( "];\n" );
      ok = astQuadApprox( map, lb, ub, 3, 3, fit, &rms );
      printf( "\n/// astQuadApprox of the ShiftMap over [0, 2] x [0, 3]: its\n"
              "/// coefficients, RMS residual and whether it was fitted.\n"
              "pub const SHIFT_INF_QUAD: (&[f64], f64, bool) = (" );
      axis( fit, 12 );
      printf( ", " );
      lit( rms );
      printf( ", %s);\n", ok ? "true" : "false" );
   }

/* astMapBox of a TAN WcsMap over a box that reaches the native equator,
   where the projection overflows to an infinite coordinate. */
   {
      double lb[ 2 ] = { -1.0, -1.0 }, ub[ 2 ] = { 1.0, 1.0 };
      double out_lb, out_ub, xl[ 2 ], xu[ 2 ];
      int i;
      AstMapping *map = (AstMapping *) astWcsMap( 2, AST__TAN, 1, 2, " " );
      printf( "\n/// astMapBox of a TAN WcsMap over [-1, 1] x [-1, 1]: the lower and\n"
              "/// upper bound of each output.\n"
              "pub const TAN_MAP_BOX: &[(f64, f64)] = &[" );
      for( i = 1; i <= 2; i++ ) {
         astMapBox( map, lb, ub, 1, i, &out_lb, &out_ub, xl, xu );
         printf( "%s(", i > 1 ? ", " : "" );
         lit( out_lb );
         printf( ", " );
         lit( out_ub );
         printf( ")" );
      }
      printf( "];\n" );
   }
   astEnd;
   return astOK ? 0 : 1;
}
