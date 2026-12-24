/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* fitschan_fiducial_probe -- capture what a FITS-WCS read gives for headers
 * whose fiducial point is not the reference point of the projection.
 *
 * A non-zero PVi_0 on the longitude axis says that PVi_1 and PVi_2 are the
 * native longitude and latitude of the point that has the CRVAL values
 * (FITS-WCS paper II, section 2.5). WcsCelestial (fitschan.c) then shifts
 * intermediate world coordinates by the projection plane coordinates of
 * that point, unless the projection is TPN, which uses PVi_0 for a
 * correction term, or the point cannot be projected. CelestialAxes makes the
 * matching shift when a FrameSet is written.
 *
 * The headers are every projection with the fiducial point at native (0,50),
 * at native (20,35), and with PVi_0 set but PVi_1 and PVi_2 left at their
 * defaults, then single headers that vary one thing: the values given, the
 * order and number of the axes, rotation, the axis description, the native
 * position of the celestial pole and the way it is given, and the encoding.
 *
 * For each header, one line per item:
 *
 *   ! <status>            the read failed; or "= none" for no FrameSet
 *   > <pixel> : <world>   the world coordinates of a pixel, the reference
 *                         pixel first
 *   < <pixel>             the pixel those world coordinates map back to
 *   | <line>              the FrameSet's native dump, for most single headers
 *   # <card>              the FrameSet written with FITS-WCS encoding
 *
 * Prints Rust source for crates/starlink-ast/tests/fitschan_fiducial_oracle/cases.rs:
 *
 *   ./fitschan_fiducial_probe > ../../crates/starlink-ast/tests/fitschan_fiducial_oracle/cases.rs
 */
#include <stdio.h>
#include <string.h>
#include "ast.h"

#define MXCARD 40

static void quoted( const char *s ) {
   putchar( '"' );
   for( ; *s; s++ ) {
      if( *s == '"' || *s == '\\' ) putchar( '\\' );
      if( *s == '\t' ) {
         printf( "\\t" );
      } else {
         putchar( *s );
      }
   }
   putchar( '"' );
}

/* One line of the transcript. */
static void line( const char *prefix, const char *text ) {
   char buf[ 400 ];
   snprintf( buf, sizeof( buf ), "%s%s", prefix, text );
   printf( "            " );
   quoted( buf );
   printf( ",\n" );
}

static void sink( const char *text ) {
   line( "| ", text );
}

/* Append a coordinate to "buf": BAD, or enough digits to be exact. */
static void number( char *buf, size_t size, double value ) {
   size_t n = strlen( buf );
   if( value == AST__BAD ) {
      snprintf( buf + n, size - n, " BAD" );
   } else {
      snprintf( buf + n, size - n, " %.17g", value );
   }
}

/* Where some pixels are in the world, and back. The first is the reference
   pixel of every header here. */
static void positions( AstFrameSet *fs ) {
   static const double pixel[ 5 ][ 3 ] = { { 50, 40, 1 }, { 1, 1, 1 }, { 90, 25, 2 },
                                           { 20, 70, 3 }, { 51.5, 38.25, 1.5 } };
   int nin = astGetI( fs, "Nin" );
   int nout = astGetI( fs, "Nout" );
   int i, j;

   for( i = 0; i < 5; i++ ) {
      double world[ 3 ], back[ 3 ];
      char buf[ 400 ] = "";
      astTranN( fs, 1, nin, 1, pixel[ i ], 1, nout, 1, world );
      for( j = 0; j < nin; j++ ) number( buf, sizeof( buf ), pixel[ i ][ j ] );
      strcat( buf, " :" );
      for( j = 0; j < nout; j++ ) number( buf, sizeof( buf ), world[ j ] );
      line( ">", buf );

      astTranN( fs, 1, nout, 1, world, 0, nin, 1, back );
      buf[ 0 ] = 0;
      for( j = 0; j < nin; j++ ) number( buf, sizeof( buf ), back[ j ] );
      line( "<", buf );
   }
}

static void emit( const char *name, const char *settings, int dump, const char **header ) {
   AstFitsChan *fc;
   AstObject *obj;
   char card[ 81 ];
   int i;

   astBegin;
   printf( "    (\n        " );
   quoted( name );
   printf( ",\n        " );
   quoted( settings );
   printf( ",\n        &[\n" );
   for( i = 0; header[ i ]; i++ ) {
      printf( "            " );
      quoted( header[ i ] );
      printf( ",\n" );
   }
   printf( "        ],\n        &[\n" );

   fc = astFitsChan( NULL, NULL, "%s", settings );
   for( i = 0; header[ i ]; i++ ) astPutFits( fc, header[ i ], 0 );
   astClear( fc, "Card" );
   obj = astRead( fc );
   if( !astOK ) {
      snprintf( card, sizeof( card ), "%d", astStatus );
      astClearStatus;
      line( "! ", card );
   } else if( !obj ) {
      line( "= ", "none" );
   } else {
      positions( (AstFrameSet *) obj );
      if( dump ) {
         AstChannel *ch = astChannel( NULL, sink, " " );
         astWrite( ch, obj );
         ch = astAnnul( ch );
      }

/* The FrameSet as a FITS-WCS header of its own. */
      fc = astFitsChan( NULL, NULL, "Encoding=FITS-WCS" );
      if( !astWrite( fc, obj ) ) line( "# ", "not written" );
      astClear( fc, "Card" );
      while( astFindFits( fc, "%f", card, 1 ) ) line( "# ", card );
   }
   if( !astOK ) {
      snprintf( card, sizeof( card ), "%d", astStatus );
      astClearStatus;
      line( "! ", card );
   }
   printf( "        ],\n    ),\n" );
   astEnd;
}

/* The header of a projection: two axes on ICRS, half a degree per pixel. */
static void projection( const char *code, const char *const *pv, const char *label,
                        const char *const *fiducial ) {
   char ctype1[ 40 ], ctype2[ 40 ], name[ 60 ];
   const char *h[ MXCARD ];
   int n = 0;

   snprintf( ctype1, sizeof( ctype1 ), "CTYPE1  = 'RA---%s'", code );
   snprintf( ctype2, sizeof( ctype2 ), "CTYPE2  = 'DEC--%s'", code );
   snprintf( name, sizeof( name ), "%s_%s", code, label );
   h[ n++ ] = ctype1;
   h[ n++ ] = ctype2;
   h[ n++ ] = "CRPIX1  = 50.0";
   h[ n++ ] = "CRPIX2  = 40.0";
   h[ n++ ] = "CDELT1  = -0.5";
   h[ n++ ] = "CDELT2  = 0.5";
   h[ n++ ] = "CRVAL1  = 10.0";
   h[ n++ ] = "CRVAL2  = 50.0";
   h[ n++ ] = "RADESYS = 'ICRS'";
   for( ; *pv; pv++ ) h[ n++ ] = *pv;
   for( ; *fiducial; fiducial++ ) h[ n++ ] = *fiducial;
   h[ n ] = NULL;
   emit( name, "Encoding=FITS-WCS", 0, h );
}

/* An SFL header with the fiducial point at native (0,50), followed by the
   given cards. */
#define SFL "CTYPE1  = 'RA---SFL'", "CTYPE2  = 'DEC--SFL'", "CRPIX1  = 50.0", \
            "CRPIX2  = 40.0", "CDELT1  = -0.5", "CDELT2  = 0.5", \
            "CRVAL1  = 10.0", "CRVAL2  = 50.0", "RADESYS = 'ICRS'"
#define FIDUCIAL "PV1_0   = 1.0", "PV1_1   = 0.0", "PV1_2   = 50.0"

#define ONE( name, settings, ... ) \
   do { \
      const char *h[] = { __VA_ARGS__, NULL }; \
      emit( name, settings, 1, h ); \
   } while( 0 )

int main( void ) {
   static const struct {
      const char *code;
      const char *pv[ 5 ];
   } projs[] = {
      { "AZP", { "PV2_1   = 2.0", "PV2_2   = 30.0" } },
      { "SZP", { "PV2_1   = 2.0", "PV2_2   = 180.0", "PV2_3   = 60.0" } },
      { "TAN", { NULL } },
      { "STG", { NULL } },
      { "SIN", { "PV2_1   = 0.0", "PV2_2   = 0.0" } },
      { "ARC", { NULL } },
      { "ZPN", { "PV2_1   = 1.0", "PV2_3   = -0.05" } },
      { "ZEA", { NULL } },
      { "AIR", { "PV2_1   = 45.0" } },
      { "CYP", { "PV2_1   = 1.0", "PV2_2   = 1.0" } },
      { "CEA", { "PV2_1   = 1.0" } },
      { "CAR", { NULL } },
      { "MER", { NULL } },
      { "SFL", { NULL } },
      { "PAR", { NULL } },
      { "MOL", { NULL } },
      { "AIT", { NULL } },
      { "COP", { "PV2_1   = 25.0", "PV2_2   = 15.0" } },
      { "COE", { "PV2_1   = 25.0", "PV2_2   = 15.0" } },
      { "COD", { "PV2_1   = 25.0", "PV2_2   = 15.0" } },
      { "COO", { "PV2_1   = 25.0", "PV2_2   = 15.0" } },
      { "PCO", { NULL } },
      { "BON", { "PV2_1   = 25.0" } },
      { "TSC", { NULL } },
      { "CSC", { NULL } },
      { "QSC", { NULL } },
      { "HPX", { NULL } },
      { "XPH", { NULL } },
      { "TPN", { "PV2_1   = 1.0" } },
   };
   static const char *const at_0_50[] = { FIDUCIAL, NULL };
   static const char *const at_20_35[] = { "PV1_0   = 1.0", "PV1_1   = 20.0", "PV1_2   = 35.0", NULL };
   static const char *const by_default[] = { "PV1_0   = 1.0", NULL };
   size_t i;

   printf( "// Generated by tools/oracle_fixtures/fitschan_fiducial_probe.c; do not edit.\n" );
   printf( "pub const CASES: &[(&str, &str, &[&str], &[&str])] = &[\n" );

   for( i = 0; i < sizeof( projs )/sizeof( projs[ 0 ] ); i++ ) {
      projection( projs[ i ].code, projs[ i ].pv, "at_0_50", at_0_50 );
      projection( projs[ i ].code, projs[ i ].pv, "at_20_35", at_20_35 );
      projection( projs[ i ].code, projs[ i ].pv, "by_default", by_default );
   }

/* The parameters given. */
   ONE( "shift", "Encoding=FITS-WCS", SFL, FIDUCIAL );
   ONE( "pv0_zero", "Encoding=FITS-WCS", SFL, "PV1_0   = 0.0", "PV1_1   = 0.0", "PV1_2   = 50.0" );
   ONE( "pv0_absent", "Encoding=FITS-WCS", SFL, "PV1_1   = 0.0", "PV1_2   = 50.0" );
   ONE( "pv0_negative", "Encoding=FITS-WCS", SFL, "PV1_0   = -1.0", "PV1_1   = 0.0", "PV1_2   = 50.0" );
   ONE( "pv0_fraction", "Encoding=FITS-WCS", SFL, "PV1_0   = 0.1", "PV1_1   = 0.0", "PV1_2   = 50.0" );
   ONE( "longitude_only", "Encoding=FITS-WCS", SFL, "PV1_0   = 1.0", "PV1_1   = 25.0" );
   ONE( "latitude_only", "Encoding=FITS-WCS", SFL, "PV1_0   = 1.0", "PV1_2   = 25.0" );
   ONE( "on_latitude_axis", "Encoding=FITS-WCS", SFL, "PV2_0   = 1.0", "PV2_1   = 0.0", "PV2_2   = 50.0" );

/* A fiducial point that the projection does not reach, or only just. */
   ONE( "unprojectable", "Encoding=FITS-WCS", "CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'",
        "CRPIX1  = 50.0", "CRPIX2  = 40.0", "CDELT1  = -0.5", "CDELT2  = 0.5", "CRVAL1  = 10.0",
        "CRVAL2  = 50.0", "RADESYS = 'ICRS'", "PV1_0   = 1.0", "PV1_1   = 0.0", "PV1_2   = -10.0" );
   ONE( "native_pole", "Encoding=FITS-WCS", SFL, "PV1_0   = 1.0", "PV1_1   = 0.0", "PV1_2   = 90.0" );
   ONE( "mercator_pole", "Encoding=FITS-WCS", "CTYPE1  = 'RA---MER'", "CTYPE2  = 'DEC--MER'",
        "CRPIX1  = 50.0", "CRPIX2  = 40.0", "CDELT1  = -0.5", "CDELT2  = 0.5", "CRVAL1  = 10.0",
        "CRVAL2  = 50.0", "RADESYS = 'ICRS'", "PV1_0   = 1.0", "PV1_1   = 0.0", "PV1_2   = 90.0" );

/* The axes: latitude first, rotated, in a cube with a spectral axis before,
   between and after, and in an alternate axis description. */
   ONE( "latitude_first", "Encoding=FITS-WCS", "CTYPE1  = 'DEC--SFL'", "CTYPE2  = 'RA---SFL'",
        "CRPIX1  = 50.0", "CRPIX2  = 40.0", "CDELT1  = 0.5", "CDELT2  = -0.5", "CRVAL1  = 50.0",
        "CRVAL2  = 10.0", "RADESYS = 'ICRS'", "PV2_0   = 1.0", "PV2_1   = 20.0", "PV2_2   = 50.0" );
   ONE( "rotated", "Encoding=FITS-WCS", SFL, FIDUCIAL, "PC1_1   = 0.8660254037844387",
        "PC1_2   = -0.5", "PC2_1   = 0.5", "PC2_2   = 0.8660254037844387" );
   ONE( "cube_last", "Encoding=FITS-WCS", "CTYPE1  = 'RA---SFL'", "CTYPE2  = 'DEC--SFL'",
        "CTYPE3  = 'FREQ'", "CRPIX1  = 50.0", "CRPIX2  = 40.0", "CRPIX3  = 1.0", "CDELT1  = -0.5",
        "CDELT2  = 0.5", "CDELT3  = 1.0E6", "CRVAL1  = 10.0", "CRVAL2  = 50.0", "CRVAL3  = 1.4E9",
        "RADESYS = 'ICRS'", "PV1_0   = 1.0", "PV1_1   = 20.0", "PV1_2   = 50.0" );
   ONE( "cube_first", "Encoding=FITS-WCS", "CTYPE1  = 'FREQ'", "CTYPE2  = 'RA---SFL'",
        "CTYPE3  = 'DEC--SFL'", "CRPIX1  = 50.0", "CRPIX2  = 40.0", "CRPIX3  = 1.0", "CDELT1  = 1.0E6",
        "CDELT2  = -0.5", "CDELT3  = 0.5", "CRVAL1  = 1.4E9", "CRVAL2  = 10.0", "CRVAL3  = 50.0",
        "RADESYS = 'ICRS'", "PV2_0   = 1.0", "PV2_1   = 20.0", "PV2_2   = 50.0" );
   ONE( "cube_between", "Encoding=FITS-WCS", "CTYPE1  = 'DEC--SFL'", "CTYPE2  = 'FREQ'",
        "CTYPE3  = 'RA---SFL'", "CRPIX1  = 50.0", "CRPIX2  = 40.0", "CRPIX3  = 1.0", "CDELT1  = 0.5",
        "CDELT2  = 1.0E6", "CDELT3  = -0.5", "CRVAL1  = 50.0", "CRVAL2  = 1.4E9", "CRVAL3  = 10.0",
        "RADESYS = 'ICRS'", "PV3_0   = 1.0", "PV3_1   = 20.0", "PV3_2   = 50.0" );
   ONE( "alternate", "Encoding=FITS-WCS", SFL, "CTYPE1A = 'GLON-CAR'", "CTYPE2A = 'GLAT-CAR'",
        "CRPIX1A = 50.0", "CRPIX2A = 40.0", "CDELT1A = -0.5", "CDELT2A = 0.5", "CRVAL1A = 120.0",
        "CRVAL2A = 30.0", "PV1_0A  = 1.0", "PV1_1A  = 0.0", "PV1_2A  = 40.0" );

/* The native position of the celestial pole. */
   ONE( "lonpole", "Encoding=FITS-WCS", SFL, FIDUCIAL, "LONPOLE = 60.0" );
   ONE( "latpole", "Encoding=FITS-WCS", SFL, "PV1_0   = 1.0", "PV1_1   = 0.0", "PV1_2   = 20.0",
        "LATPOLE = -30.0" );
   ONE( "pv3", "Encoding=FITS-WCS", SFL, FIDUCIAL, "PV1_3   = 60.0" );
   ONE( "pv3_and_lonpole", "Encoding=FITS-WCS", SFL, FIDUCIAL, "PV1_3   = 60.0", "LONPOLE = 10.0" );
   ONE( "pv4", "Encoding=FITS-WCS", SFL, "PV1_0   = 1.0", "PV1_1   = 0.0", "PV1_2   = 20.0",
        "PV1_4   = -30.0" );
   ONE( "pv4_and_latpole", "Encoding=FITS-WCS", SFL, "PV1_0   = 1.0", "PV1_1   = 0.0",
        "PV1_2   = 20.0", "PV1_4   = -30.0", "LATPOLE = 90.0" );
   ONE( "pv3_no_shift", "Encoding=FITS-WCS", SFL, "PV1_3   = 60.0" );
   ONE( "pv3_and_lonpole_no_shift", "Encoding=FITS-WCS", SFL, "PV1_3   = 60.0", "LONPOLE = 10.0" );
   ONE( "pv4_and_latpole_no_shift", "Encoding=FITS-WCS", SFL, "PV1_4   = -30.0", "LATPOLE = 90.0" );
   ONE( "latitude_out_of_range", "Encoding=FITS-WCS", "CTYPE1  = 'RA---SFL'", "CTYPE2  = 'DEC--SFL'",
        "CRPIX1  = 50.0", "CRPIX2  = 40.0", "CDELT1  = -0.5", "CDELT2  = 0.5", "CRVAL1  = 10.0",
        "CRVAL2  = 95.0", "RADESYS = 'ICRS'", FIDUCIAL );

/* A CAR projection, and one read as a linear Mapping, which has no
   projection parameters and so no shift. */
   ONE( "car", "Encoding=FITS-WCS,CarLin=0", "CTYPE1  = 'RA---CAR'", "CTYPE2  = 'DEC--CAR'",
        "CRPIX1  = 50.0", "CRPIX2  = 40.0", "CDELT1  = -0.5", "CDELT2  = 0.5", "CRVAL1  = 10.0",
        "CRVAL2  = 50.0", "RADESYS = 'ICRS'", FIDUCIAL );
   ONE( "car_linear", "Encoding=FITS-WCS,CarLin=1", "CTYPE1  = 'RA---CAR'", "CTYPE2  = 'DEC--CAR'",
        "CRPIX1  = 50.0", "CRPIX2  = 40.0", "CDELT1  = -0.5", "CDELT2  = 0.5", "CRVAL1  = 10.0",
        "CRVAL2  = 50.0", "RADESYS = 'ICRS'", FIDUCIAL );

/* TPN, whose PVi_0 is a correction term. */
   ONE( "tpn", "Encoding=FITS-WCS", "CTYPE1  = 'RA---TPN'", "CTYPE2  = 'DEC--TPN'",
        "CRPIX1  = 50.0", "CRPIX2  = 40.0", "CDELT1  = -0.01", "CDELT2  = 0.01", "CRVAL1  = 10.0",
        "CRVAL2  = 50.0", "RADESYS = 'ICRS'", "PV1_0   = 0.1", "PV1_1   = 1.0", "PV2_0   = -0.2",
        "PV2_1   = 1.0" );

/* The encoding found from the header, which has no other sign of it. */
   ONE( "default_encoding", "", SFL, FIDUCIAL );

/* A distorted projection. Its dump is left out, since the inverse distortion
   in it is fitted, which is not what is looked at here. */
   {
      const char *h[] = { "CTYPE1  = 'RA---TAN-SIP'", "CTYPE2  = 'DEC--TAN-SIP'",
         "CRPIX1  = 50.0", "CRPIX2  = 40.0", "CDELT1  = -0.01", "CDELT2  = 0.01",
         "CRVAL1  = 10.0", "CRVAL2  = 50.0", "RADESYS = 'ICRS'", "PV1_0   = 1.0",
         "PV1_1   = 0.0", "PV1_2   = 85.0", "A_ORDER = 2", "B_ORDER = 2",
         "A_2_0   = 1.0E-5", "B_0_2   = 2.0E-5", NULL };
      emit( "sip", "Encoding=FITS-WCS", 0, h );
   }

   printf( "];\n" );
   return 0;
}
