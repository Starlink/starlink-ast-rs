/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* flux_dsb_probe -- capture what the C library does with a DSBSpecFrame as
 * the SpecFrame of a FluxFrame or a SpecFluxFrame, and with plain
 * SpecFrames beside them: the Mapping astConvert finds between every pair
 * of FluxFrames (fluxframe.c MakeFluxMapping) and of SpecFluxFrames
 * (specfluxframe.c MakeSFMapping), and the class of the axes picked and of
 * the Frames found in a SpecFluxFrame.
 *
 * Each Frame is written out as Native text, so that the Rust test starts
 * from the same Frame.
 *
 * Prints Rust source for crates/starlink-ast/tests/flux_dsb_oracle/cases.rs:
 *
 *   ./flux_dsb_probe > ../../crates/starlink-ast/tests/flux_dsb_oracle/cases.rs
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ast.h"

/* DSBCentre is given in the System and Unit the Frame has by then, and the
   local oscillator is at DSBCentre + IF, 341.8 GHz, so that the upper
   sideband is the observed one. */
#define GHZ "System=FREQ,Unit=GHz,"
#define USB GHZ "DSBCentre=345.8,IF=-4,SideBand=USB"
#define LSB GHZ "DSBCentre=345.8,IF=-4,SideBand=LSB"
#define TOPO "StdOfRest=Topo,"
#define MOVING "StdOfRest=LSRK,RefRA=4:15:0,RefDec=30:0:0,Epoch=2005.5," \
               "ObsLat=N19:49,ObsLon=W155:28,RestFreq=345.8,"
#define VELO ",System=VRAD,Unit=km/s"

/* The SpecFrames: a name, whether it is a DSBSpecFrame, and its settings. */
static const struct { const char *name; int dsb; const char *set; } specs[] = {
   { "spec", 0, TOPO "System=FREQ,Unit=GHz" },
   { "spec_other", 0, TOPO "System=FREQ,Unit=GHz,Domain=OTHER" },
   { "spec_moving", 0, MOVING "System=VRAD,Unit=km/s" },
   { "usb", 1, TOPO USB },
   { "lsb", 1, TOPO LSB },
   { "usb_align", 1, TOPO USB ",AlignSideBand=1" },
   { "lsb_align", 1, TOPO LSB ",AlignSideBand=1" },
   { "usb_moving", 1, MOVING USB ",AlignSideBand=1" VELO },
   { "lsb_moving", 1, MOVING LSB ",AlignSideBand=1" VELO },
};

static AstSpecFrame *spec( const char *name ) {
   size_t i;
   for( i = 0; i < sizeof( specs )/sizeof( specs[ 0 ] ); i++ ) {
      if( strcmp( specs[ i ].name, name ) ) continue;
      if( specs[ i ].dsb ) return (AstSpecFrame *) astDSBSpecFrame( "%s", specs[ i ].set );
      return astSpecFrame( "%s", specs[ i ].set );
   }
   return NULL;
}

/* The FluxFrames: SpecVal, SpecFrame and settings. 338.6 GHz is the image
   of 345 GHz about the local oscillator at 341.8 GHz. */
#define NU "System=FLXDN,Unit=Jy"
#define LAMBDA "System=FLXDNW"
static const struct { const char *name; double val; const char *spec; const char *set; } fluxes[] = {
   { "spec_nu", 345.0, "spec", NU },
   { "spec_lambda", 345.0, "spec", LAMBDA },
   { "spec_lambda_image", 338.6, "spec", LAMBDA },
   { "other_lambda", 345.0, "spec_other", LAMBDA },
   { "moving_lambda", 10.0, "spec_moving", LAMBDA },
   { "usb_nu", 345.0, "usb", NU },
   { "usb_lambda", 345.0, "usb", LAMBDA },
   { "lsb_lambda", 345.0, "lsb", LAMBDA },
   { "usb_align_nu", 345.0, "usb_align", NU },
   { "usb_align_lambda", 345.0, "usb_align", LAMBDA },
   { "lsb_align_lambda", 345.0, "lsb_align", LAMBDA },
   { "lsb_align_lambda_image", 338.6, "lsb_align", LAMBDA },
   { "usb_moving_nu", 10.0, "usb_moving", NU },
   { "usb_moving_lambda", 10.0, "usb_moving", LAMBDA },
   { "lsb_moving_lambda", 10.0, "lsb_moving", LAMBDA },
};
#define NFLUX ( (int) ( sizeof( fluxes )/sizeof( fluxes[ 0 ] ) ) )

static AstFrame *flux( int i ) {
   return (AstFrame *) astFluxFrame( fluxes[ i ].val, spec( fluxes[ i ].spec ),
                                     "%s", fluxes[ i ].set );
}

/* The SpecFluxFrames: SpecFrame, its further settings, the FluxFrame's
   settings and whether the axes are swapped. */
static const struct { const char *name; const char *spec; const char *sset; const char *fset; int swap; } sfluxes[] = {
   { "spec_nu", "spec", "", NU, 0 },
   { "spec_lambda", "spec", "System=WAVE,Unit=um", LAMBDA, 0 },
   { "other_lambda", "spec_other", "System=WAVE,Unit=um", LAMBDA, 0 },
   { "usb_nu", "usb", "", NU, 0 },
   { "usb_nu_swapped", "usb", "", NU, 1 },
   { "lsb_lambda", "lsb", "System=WAVE,Unit=um", LAMBDA, 0 },
   { "usb_align_nu", "usb_align", "", NU, 0 },
   { "lsb_align_lambda", "lsb_align", "System=WAVE,Unit=um", LAMBDA, 0 },
   { "usb_moving_nu", "usb_moving", "System=FREQ,Unit=GHz", NU, 0 },
   { "lsb_moving_lambda", "lsb_moving", "System=WAVE,Unit=um", LAMBDA, 0 },
};
#define NSFLUX ( (int) ( sizeof( sfluxes )/sizeof( sfluxes[ 0 ] ) ) )

static AstFrame *sflux( int i ) {
   int perm[ 2 ] = { 2, 1 };
   AstSpecFrame *s = spec( sfluxes[ i ].spec );
   AstSpecFluxFrame *result;
   if( sfluxes[ i ].sset[ 0 ] ) astSet( s, "%s", sfluxes[ i ].sset );
   result = astSpecFluxFrame( s, astFluxFrame( AST__BAD, NULL, "%s", sfluxes[ i ].fset ), " " );
   if( sfluxes[ i ].swap ) astPermAxes( result, perm );
   return (AstFrame *) result;
}

static void flit( double value ) {
   char buf[ 40 ];
   if( value == AST__BAD ) {
      fprintf( stderr, "flux_dsb_probe: a conversion gives a bad value\n" );
      exit( 1 );
   }
   snprintf( buf, sizeof( buf ), "%.17g", value );
   fputs( buf, stdout );
   if( !strpbrk( buf, ".en" ) ) fputs( ".0", stdout );
}

static void text( const char *name, AstFrame *frame ) {
   char *dump = astToString( frame );
   printf( "    (\n        \"%s\",\n        r#\"%s\"#,\n    ),\n", name, dump );
   astFree( dump );
}

/* One conversion: the point carried forwards, and the result of that
   carried back. */
static void convert( const char *a, const char *b, AstFrame *from, AstFrame *to, const double *in ) {
   int n = astGetI( from, "Naxes" ), i, dir;
   double out[ 2 ][ 2 ];
   AstFrameSet *fs = astConvert( from, to, "" );
   printf( "    (\"%s\", \"%s\", ", a, b );
   if( !fs ) {
      printf( "None),\n" );
      return;
   }
   astTranN( fs, 1, n, 1, in, 1, n, 1, out[ 0 ] );
   astTranN( fs, 1, n, 1, out[ 0 ], 0, n, 1, out[ 1 ] );
   printf( "Some([&[" );
   for( dir = 0; dir < 2; dir++ ) {
      if( dir ) printf( "], &[" );
      for( i = 0; i < n; i++ ) {
         if( i ) printf( ", " );
         flit( out[ dir ][ i ] );
      }
   }
   printf( "]])),\n" );
}

int main( void ) {
   int status_value = 0, *status = &status_value, i, j;
   astWatch( status );
   astBegin;

   printf( "// Generated by tools/oracle_fixtures/flux_dsb_probe.c against the C\n"
           "// library at the submodule pin. Do not edit.\n\n"
           "#![allow(clippy::excessive_precision)]\n\n"
           "/// A conversion between two named Frames: the point carried forwards,\n"
           "/// and that carried back, or `None` if C finds no conversion.\n"
           "pub type Conversion = (&'static str, &'static str, Option<[&'static [f64]; 2]>);\n\n"
           "/// A SpecFluxFrame, the class of a template, and the class and Title of\n"
           "/// the Frame the template finds in it.\n"
           "pub type Found = (&'static str, &'static str, Option<(&'static str, &'static str)>);\n\n" );

   printf( "/// The FluxFrames, as C writes them.\n"
           "pub const FLUX: &[(&str, &str)] = &[\n" );
   for( i = 0; i < NFLUX; i++ ) text( fluxes[ i ].name, flux( i ) );
   printf( "];\n\n/// The SpecFluxFrames, as C writes them.\n"
           "pub const SPECFLUX: &[(&str, &str)] = &[\n" );
   for( i = 0; i < NSFLUX; i++ ) text( sfluxes[ i ].name, sflux( i ) );

   printf( "];\n\n/// The flux 1.5 between every pair of FluxFrames.\n"
           "pub const FLUX_CONVERSIONS: &[Conversion] = &[\n" );
   for( i = 0; i < NFLUX; i++ ) {
      for( j = 0; j < NFLUX; j++ ) {
         double in[ 1 ] = { 1.5 };
         convert( fluxes[ i ].name, fluxes[ j ].name, flux( i ), flux( j ), in );
      }
   }

   printf( "];\n\n/// 345 GHz, in the Frame's own units, and the flux 1.5 between every pair\n"
           "/// of different SpecFluxFrames.\n"
           "pub const SPECFLUX_CONVERSIONS: &[Conversion] = &[\n" );
   for( i = 0; i < NSFLUX; i++ ) {
      int wave = strstr( sfluxes[ i ].sset, "WAVE" ) != NULL, swap = sfluxes[ i ].swap;
      for( j = 0; j < NSFLUX; j++ ) {
         double in[ 2 ];
         if( j == i ) continue;
         in[ swap ] = wave ? 868.963646 : 345.0;
         in[ !swap ] = 1.5;
         convert( sfluxes[ i ].name, sfluxes[ j ].name, sflux( i ), sflux( j ), in );
      }
   }

   printf( "];\n\n/// `(SpecFluxFrame, picked axis, class, Label(1), Domain)`.\n"
           "pub const PICKS: &[(&str, usize, &str, &str, &str)] = &[\n" );
   for( i = 0; i < NSFLUX; i++ ) {
      for( j = 1; j <= 2; j++ ) {
         AstFrame *f = astPickAxes( sflux( i ), 1, &j, NULL );
         printf( "    (\"%s\", %d, \"%s\", \"%s\", \"%s\"),\n", sfluxes[ i ].name, j,
                 astGetC( f, "Class" ), astGetC( f, "Label(1)" ), astGetC( f, "Domain" ) );
      }
   }

   printf( "];\n\n/// What a template of each class, its MaxAxes set to 2, finds in every\n"
           "/// SpecFluxFrame.\n"
           "pub const FOUND: &[Found] = &[\n" );
   for( i = 0; i < NSFLUX; i++ ) {
      for( j = 0; j < 3; j++ ) {
         static const char *names[] = { "SpecFrame", "DSBSpecFrame", "FluxFrame" };
         AstFrame *t = j == 0 ? (AstFrame *) astSpecFrame( " " ) :
                       j == 1 ? (AstFrame *) astDSBSpecFrame( " " ) :
                                (AstFrame *) astFluxFrame( AST__BAD, NULL, " " );
         AstFrameSet *fs;
         astSetI( t, "MaxAxes", 2 );
         fs = astFindFrame( sflux( i ), t, "" );
         printf( "    (\"%s\", \"%s\", ", sfluxes[ i ].name, names[ j ] );
         if( fs ) {
            AstFrame *f = astGetFrame( fs, AST__CURRENT );
            printf( "Some((\"%s\", \"%s\"))),\n", astGetC( f, "Class" ), astGetC( f, "Title" ) );
         } else {
            printf( "None),\n" );
         }
      }
   }
   printf( "];\n" );

   astEnd;
   if( !astOK ) {
      fprintf( stderr, "flux_dsb_probe: the C library reported an error\n" );
      return 1;
   }
   return 0;
}
