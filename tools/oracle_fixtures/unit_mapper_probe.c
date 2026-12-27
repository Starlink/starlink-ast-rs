/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* unit_mapper_probe -- capture the scale factors AST derives from unit
 * strings, and how it combines them when it simplifies a chain of
 * ZoomMaps.
 *
 * Four tables:
 *
 * - UNIT_CASES: the Mapping astUnitMapper builds between two unit strings
 *   (unit.c astUnitMapper_), as seen through astConvert between two
 *   one-axis Frames that have ActiveUnit set (frame.c SubFrame calls
 *   astUnitMapper for each axis).
 *
 * - SPEC_CASES: astConvert between two SpecFrames in the same System but
 *   different Units. specframe.c MakeSpecMapping sandwiches the SpecMap
 *   between two astUnitMapper ZoomMaps, and frame.c ConvertX joins the
 *   result to the inverse of the "to" Frame's mapping to itself, so the
 *   simplified Mapping comes from zoommap.c MapMerge combining forward and
 *   inverted ZoomMaps.
 *
 * - ZOOM_CASES: astSimplify of a series CmpMap of two or three ZoomMaps,
 *   each possibly inverted (zoommap.c MapMerge).
 *
 * - INVALID_CASES: what astConvert does with a units string that has no
 *   units in it or cannot be parsed: the first message CreateTree or MakeTree
 *   reports, or none if it finds no conversion.
 *
 * Each Mapping is applied to a fixed set of values in both directions, so
 * the scale factor is compared bit-for-bit without depending on the
 * Mapping class.
 *
 * The probe defines astPutErr itself to collect the messages, so it does
 * not link libast_err. The message naming this file and a line ("AST: Error
 * in routine ...") is dropped.
 *
 * Prints Rust source for crates/starlink-ast/tests/unit_mapper_oracle/cases.rs:
 *
 *   ./unit_mapper_probe > ../../crates/starlink-ast/tests/unit_mapper_oracle/cases.rs
 */
#include <stdio.h>
#include <string.h>
#include "ast.h"

static void flit( double value ) {
   char buf[ 40 ];
   if( value == AST__BAD ) { fputs( "BAD", stdout ); return; }
   snprintf( buf, sizeof( buf ), "%.17g", value );
   fputs( buf, stdout );
   if( !strpbrk( buf, ".en" ) ) fputs( ".0", stdout );
}

/* The first message of the last error. */
static char first_message[ 200 ];

void astPutErr_( int status_value, const char *message ) {
   (void) status_value;
   if( strncmp( message, "AST: Error", 10 ) && !first_message[ 0 ] ) {
      snprintf( first_message, sizeof( first_message ), "%s", message );
   }
}

#define NVAL 4
static const double values[ NVAL ] = { 1.0, 2.5, 1.0e9, -3.75e-4 };

static const char *unit_pairs[][ 2 ] = {
   { "Hz", "GHz" }, { "GHz", "Hz" }, { "Hz", "MHz" }, { "MHz", "Hz" },
   { "MHz", "GHz" }, { "GHz", "MHz" }, { "kHz", "GHz" }, { "Hz", "THz" },
   { "m", "km" }, { "km", "m" }, { "m", "Angstrom" }, { "Angstrom", "m" },
   { "Angstrom", "nm" }, { "nm", "Angstrom" }, { "um", "nm" }, { "mm", "um" },
   { "m", "cm" }, { "cm", "m" }, { "pc", "m" }, { "m", "pc" }, { "AU", "km" },
   { "Jy", "W/m^2/Hz" }, { "W/m^2/Hz", "Jy" }, { "mJy", "Jy" },
   { "Jy", "mJy" }, { "erg/s/cm^2/Hz", "Jy" }, { "Jy", "erg/s/cm**2/Hz" },
   { "s", "d" }, { "d", "s" }, { "s", "min" }, { "h", "s" }, { "s", "yr" },
   { "yr", "d" }, { "ms", "s" }, { "s", "us" },
   { "deg", "rad" }, { "rad", "deg" }, { "rad", "arcsec" },
   { "arcsec", "rad" }, { "arcmin", "deg" }, { "deg", "arcsec" },
   { "mas", "deg" },
   { "km/s", "m/s" }, { "m/s", "km/s" }, { "m/s", "km/h" }, { "km/h", "m/s" },
   { "eV", "J" }, { "J", "eV" }, { "keV", "erg" }, { "erg", "J" },
   { "J", "erg" }, { "W", "erg/s" }, { "Hz", "1/s" }, { "1/s", "MHz" },
   { "m**2", "cm**2" }, { "cm^3", "m^3" }, { "kg", "g" }, { "g", "kg" },
   { "solMass", "kg" }, { "G", "T" },
   { "m/s**2", "km/h**2" }, { "100 m", "km" },
   { "km", "0.01 m" }, { "2 Hz", "GHz" }, { "sqrt(Hz)", "sqrt(MHz)" },
   { "Hz**0.5", "kHz**0.5" }, { "m**-1", "cm**-1" }, { "GHz", "1/ns" },
   { "lyr", "pc" }, { "Ry", "eV" },
};

/* Each is converted to and from "m", blank units and itself in brackets. */
static const char *invalid_units[] = {
   "()", "( )", "(())", "( ( ) )", "m()", "()m", "sqrt()", "LOG()", "()**2",
   "m**()", "()/s", "m(", "m)", "(m", "sqrt(m", "m*", "*m", "/s", "m**",
   "^2", "2m", "1.5E3Hz", "ddd:mm:ss", "m_s", "m2s", "foo", "",
};

/* System, from unit, to unit. */
static const char *spec_cases[][ 3 ] = {
   { "FREQ", "Hz", "GHz" }, { "FREQ", "GHz", "Hz" }, { "FREQ", "Hz", "MHz" },
   { "FREQ", "MHz", "Hz" }, { "FREQ", "GHz", "MHz" }, { "FREQ", "MHz", "GHz" },
   { "FREQ", "kHz", "GHz" }, { "FREQ", "Hz", "THz" }, { "FREQ", "GHz", "GHz" },
   { "WAVE", "m", "Angstrom" }, { "WAVE", "Angstrom", "m" },
   { "WAVE", "nm", "Angstrom" }, { "WAVE", "Angstrom", "um" },
   { "WAVE", "m", "nm" }, { "WAVE", "um", "m" },
   { "ENER", "J", "eV" }, { "ENER", "eV", "J" }, { "ENER", "keV", "erg" },
   { "WAVN", "1/m", "1/cm" }, { "WAVN", "1/cm", "1/m" },
   { "VRAD", "m/s", "km/s" }, { "VRAD", "km/s", "m/s" },
   { "VOPT", "km/s", "m/s" }, { "VOPT", "m/s", "km/h" },
};

/* Zoom factors combined in ZOOM_CASES. */
#define NZOOM 7
static const double zooms[ NZOOM ] = {
   1.0e-9, 999999999.99999988, 1.0e-6, 1000.0, 0.017453292519943295,
   3.6, 206264.80624709636
};

static void print_images( AstMapping *map ) {
   double fwd[ NVAL ], inv[ NVAL ];
   int j;
   astTran1( map, NVAL, values, 1, fwd );
   astTran1( map, NVAL, values, 0, inv );
   printf( "[" );
   for( j = 0; j < NVAL; j++ ) {
      if( j ) printf( ", " );
      flit( fwd[ j ] );
   }
   printf( "], [" );
   for( j = 0; j < NVAL; j++ ) {
      if( j ) printf( ", " );
      flit( inv[ j ] );
   }
   printf( "]" );
}

static AstMapping *zoom( double z, int inv ) {
   AstZoomMap *map = astZoomMap( 1, z, " " );
   if( inv ) astInvert( map );
   return (AstMapping *) map;
}

int main( void ) {
   int status = 0, i, j, k, inv;
   int nunit = (int)( sizeof( unit_pairs ) / sizeof( unit_pairs[ 0 ] ) );
   int ninvalid = (int)( sizeof( invalid_units ) / sizeof( invalid_units[ 0 ] ) );
   int nspec = (int)( sizeof( spec_cases ) / sizeof( spec_cases[ 0 ] ) );
   astWatch( &status );

   printf( "// Generated by tools/oracle_fixtures/unit_mapper_probe.c against\n"
           "// the C library at 9b6bbab0.\n"
           "// Do not edit.\n\n"
           "// Each value is printed with 17 digits so that it reads back exactly.\n"
           "#![allow(clippy::excessive_precision)]\n\n"
           "/// Values each Mapping is applied to, in both directions.\n"
           "pub const VALUES: [f64; %d] = [", NVAL );
   for( j = 0; j < NVAL; j++ ) {
      if( j ) printf( ", " );
      flit( values[ j ] );
   }
   printf( "];\n\n"
           "/// Images of `VALUES` under a Mapping's forward and inverse transformations.\n"
           "pub type Images = ([f64; %d], [f64; %d]);\n\n"
           "/// `(from unit, to unit, images)`: the Mapping astConvert finds from a\n"
           "/// one-axis Frame in the first unit to one in the second, both with\n"
           "/// ActiveUnit set.\n"
           "pub const UNIT_CASES: &[(&str, &str, Images)] = &[\n", NVAL, NVAL );

   for( i = 0; i < nunit; i++ ) {
      AstFrame *from, *to;
      AstFrameSet *fs;
      astBegin;
      from = astFrame( 1, "Unit(1)=%s", unit_pairs[ i ][ 0 ] );
      to = astFrame( 1, "Unit(1)=%s", unit_pairs[ i ][ 1 ] );
      astSetActiveUnit( from, 1 );
      astSetActiveUnit( to, 1 );
      fs = astConvert( from, to, "" );
      if( !astOK || !fs ) {
         fprintf( stderr, "no conversion from %s to %s\n", unit_pairs[ i ][ 0 ],
                  unit_pairs[ i ][ 1 ] );
         return 1;
      }
      printf( "    (\"%s\", \"%s\", (", unit_pairs[ i ][ 0 ], unit_pairs[ i ][ 1 ] );
      print_images( (AstMapping *) fs );
      printf( ")),\n" );
      astEnd;
   }
   printf( "];\n\n"
           "/// `(from unit, to unit, message)`: the first message of the AST__BADUN\n"
           "/// error astConvert reports between the Frames of [`UNIT_CASES`] with\n"
           "/// these units, or `None` where it reports none and finds no conversion.\n"
           "pub const INVALID_CASES: &[(&str, &str, Option<&str>)] = &[\n" );

   for( i = 0; i < ninvalid; i++ ) {
      for( j = 0; j < 6; j++ ) {
         const char *bad = invalid_units[ i ];
         char bracketed[ 40 ];
         const char *others[ 3 ] = { "m", "", bracketed };
         const char *u1 = ( j % 2 ) ? others[ j / 2 ] : bad;
         const char *u2 = ( j % 2 ) ? bad : others[ j / 2 ];
         AstFrame *from, *to;
         AstFrameSet *fs;
         snprintf( bracketed, sizeof( bracketed ), "(%s)", bad );
         astBegin;
         from = astFrame( 1, " " );
         to = astFrame( 1, " " );
         astSetC( from, "Unit(1)", u1 );
         astSetC( to, "Unit(1)", u2 );
         astSetActiveUnit( from, 1 );
         astSetActiveUnit( to, 1 );
         first_message[ 0 ] = 0;
         fs = astConvert( from, to, "" );
         if( !astOK && astStatus != AST__BADUN ) return 1;
         if( !astOK ) {
            printf( "    (\"%s\", \"%s\", Some(\"%s\")),\n", u1, u2, first_message );
            astClearStatus;
         } else if( !fs ) {
            printf( "    (\"%s\", \"%s\", None),\n", u1, u2 );
         }
         astEnd;
      }
   }
   printf( "];\n\n"
           "/// `(system, from unit, to unit, images)`: the Mapping astConvert finds\n"
           "/// between two SpecFrames in `system`, in the two units.\n"
           "pub const SPEC_CASES: &[(&str, &str, &str, Images)] = &[\n" );

   for( i = 0; i < nspec; i++ ) {
      AstFrame *from, *to;
      AstFrameSet *fs;
      astBegin;
      from = (AstFrame *) astSpecFrame( "System=%s,Unit=%s", spec_cases[ i ][ 0 ],
                                        spec_cases[ i ][ 1 ] );
      to = (AstFrame *) astSpecFrame( "System=%s,Unit=%s", spec_cases[ i ][ 0 ],
                                      spec_cases[ i ][ 2 ] );
      fs = astConvert( from, to, "" );
      if( !astOK || !fs ) {
         fprintf( stderr, "no conversion in %s from %s to %s\n", spec_cases[ i ][ 0 ],
                  spec_cases[ i ][ 1 ], spec_cases[ i ][ 2 ] );
         return 1;
      }
      printf( "    (\"%s\", \"%s\", \"%s\", (", spec_cases[ i ][ 0 ],
              spec_cases[ i ][ 1 ], spec_cases[ i ][ 2 ] );
      print_images( (AstMapping *) fs );
      printf( ")),\n" );
      astEnd;
   }
   printf( "];\n\n"
           "/// `(zoom factors, inverted flags, images)`: the simplified series\n"
           "/// CmpMap of ZoomMaps with these factors, each inverted where flagged.\n"
           "pub const ZOOM_CASES: &[(&[f64], &[bool], Images)] = &[\n" );

   /* Every ordered pair of factors, with every combination of inversions. */
   for( i = 0; i < NZOOM; i++ ) {
      for( j = 0; j < NZOOM; j++ ) {
         for( inv = 0; inv < 4; inv++ ) {
            AstMapping *map, *simp;
            astBegin;
            map = (AstMapping *) astCmpMap( zoom( zooms[ i ], inv & 1 ),
                                            zoom( zooms[ j ], inv & 2 ), 1, " " );
            simp = astSimplify( map );
            printf( "    (&[" ); flit( zooms[ i ] ); printf( ", " ); flit( zooms[ j ] );
            printf( "], &[%s, %s], (", ( inv & 1 ) ? "true" : "false",
                    ( inv & 2 ) ? "true" : "false" );
            print_images( simp );
            printf( ")),\n" );
            astEnd;
         }
      }
   }

   /* The chain frame.c ConvertX builds for a SpecFrame unit change, and its
      relatives: three ZoomMaps whose middle one is inverted or not. */
   for( i = 0; i < 4; i++ ) {
      for( j = 0; j < 4; j++ ) {
         for( k = 0; k < 4; k++ ) {
            for( inv = 0; inv < 8; inv++ ) {
               AstMapping *map, *simp;
               astBegin;
               map = (AstMapping *) astCmpMap(
                        astCmpMap( zoom( zooms[ i ], inv & 1 ),
                                   zoom( zooms[ j ], inv & 2 ), 1, " " ),
                        zoom( zooms[ k ], inv & 4 ), 1, " " );
               simp = astSimplify( map );
               printf( "    (&[" ); flit( zooms[ i ] ); printf( ", " );
               flit( zooms[ j ] ); printf( ", " ); flit( zooms[ k ] );
               printf( "], &[%s, %s, %s], (", ( inv & 1 ) ? "true" : "false",
                       ( inv & 2 ) ? "true" : "false", ( inv & 4 ) ? "true" : "false" );
               print_images( simp );
               printf( ")),\n" );
               astEnd;
            }
         }
      }
   }
   printf( "];\n" );
   return astOK ? 0 : 1;
}
