/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* mapping_attr_strings_probe -- apply attribute strings to Mappings that
 * are not Frames with astSet, astSetC, astGetC, astTest and astClear, and
 * capture what the C library does with each: the value or flag returned, or
 * the error status and every message reported, and the Mapping's Native
 * dump afterwards. The case format is attr_strings_probe.c's, whose
 * machinery this file repeats.
 *
 * Every value is text, so the file it writes is the same on every platform.
 *
 * Prints Rust source for
 * crates/starlink-ast/tests/mapping_attr_strings_oracle/cases.rs.
 * Build and run from reference/starlink-ast/build (configured with
 * -DCMAKE_C_FLAGS=-ffp-contract=off):
 *
 *   cc -ffp-contract=off -O3 -DHAVE_CONFIG_H -I. -Isrc -I../src -I.. \
 *      ../../../tools/oracle_fixtures/mapping_attr_strings_probe.c ../src/grf_log.c \
 *      -L. -last -last_pal -last_cminpack -last_grf3d -lm -Wl,-rpath,$PWD \
 *      -o ../../../tools/oracle_fixtures/mapping_attr_strings_probe
 *   ../../../tools/oracle_fixtures/mapping_attr_strings_probe \
 *      > ../../../crates/starlink-ast/tests/mapping_attr_strings_oracle/cases.rs
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ast.h"
#include "ast_err.h"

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

enum { OP_END, OP_SET, OP_SETC, OP_GET, OP_TEST, OP_CLEAR };

struct op { int kind; const char *a; const char *b; };

#define SET( s ) { OP_SET, s, NULL }
#define SETC( n, v ) { OP_SETC, n, v }
#define GET( n ) { OP_GET, n, NULL }
#define TEST( n ) { OP_TEST, n, NULL }
#define CLEAR( n ) { OP_CLEAR, n, NULL }
/* The value and set state of an attribute. */
#define SEE( n ) GET( n ), TEST( n )
/* Set an attribute, look at it, clear it and look again. */
#define CYCLE( n, setting ) SET( setting ), SEE( n ), CLEAR( n ), SEE( n )


/* The Mapping attributes, and the Object attributes a Mapping inherits:
   their values and set states, each set and seen, each cleared and seen,
   and the errors of a read-only name and a name the class lacks. */
#define SEE_ALL \
   SEE( "Class" ), SEE( "Nin" ), SEE( "Nout" ), SEE( "Invert" ), \
   SEE( "Report" ), SEE( "IsLinear" ), SEE( "IsSimple" ), \
   SEE( "TranForward" ), SEE( "TranInverse" ), SEE( "ID" ), SEE( "Ident" ), \
   SEE( "UseDefs" )
#define MAPPING_OPS \
   SEE_ALL, \
   SET( "Invert=1" ), SET( "Report=1" ), SET( "ID=x" ), SET( "Ident=y" ), \
   SEE_ALL, \
   CLEAR( "Invert" ), CLEAR( "Report" ), CLEAR( "ID" ), CLEAR( "Ident" ), \
   SEE_ALL, \
   SET( " invert = 1 " ), SET( "Report= 0" ), GET( "Invert" ), GET( "Nin" ), \
   CLEAR( " Invert , report" ), SEE( "Invert" ), SEE( "Report" ), \
   SET( "Nin=3" ), SET( "IsSimple=1" ), SET( "TranInverse=0" ), \
   CLEAR( "Nout" ), CLEAR( "IsLinear" ), CLEAR( "TranForward" ), CLEAR( "Class" ), \
   SET( "Invert=x" ), SET( "Zoom=2" ), GET( "Zoom" ), TEST( "Zoom" ), CLEAR( "Zoom" ), \
   GET( "Equinox" ), GET( "" ), \
   SETC( "Ident", "a, b=c" ), SEE( "Ident" ), SETC( " Report ", "1" ), SEE( "Report" )

#define MAXOP 200
struct acase {
   const char *name;
   const char *object;
   struct op ops[ MAXOP ];
};

static const struct acase cases[] = {
   { "unitmap", "unitmap", { MAPPING_OPS } },
   { "shiftmap", "shiftmap", { MAPPING_OPS } },
   { "permmap_2_3", "permmap_2_3", { MAPPING_OPS } },
   { "matrixmap", "matrixmap", { MAPPING_OPS } },
   { "cmpmap_series", "cmpmap_series", { MAPPING_OPS } },
   { "shiftmap_inverted", "shiftmap_inverted", { MAPPING_OPS } },

/* The classes' own attributes, each seen, set, seen, cleared and seen, with
   the errors of values the class refuses, and a Mapping and an Object name
   to show that the chain reaches its parents. */
   { "zoommap", "zoommap", {
      SEE( "Zoom" ), CYCLE( "Zoom", "Zoom=2.5" ), SET( " zoom = 0.25 " ),
      SEE( "Zoom" ), SET( "Zoom=0" ), SEE( "Zoom" ), SET( "Zoom=x" ),
      SET( "Zoom=-4" ), GET( "Zoom" ), CLEAR( "Zoom" ), SEE( "Zoom" ),
      SEE( "Nin" ), SEE( "Invert" ), GET( "Class" ), SET( "LutInterp=1" ),
      SET( "UseDefs=0" ), SEE( "UseDefs" ), CLEAR( "UseDefs" ), SEE( "UseDefs" ),
   } },
   { "lutmap", "lutmap", {
      SEE( "LutInterp" ), CYCLE( "LutInterp", "LutInterp=1" ),
      SET( "LutInterp=5" ), SEE( "LutInterp" ), SET( "LutInterp=0" ),
      SEE( "LutInterp" ), SET( "LutInterp=x" ), SET( "LutInterp=1.5" ),
      SEE( "LutEpsilon" ), CYCLE( "LutEpsilon", "LutEpsilon=0.25" ),
      SET( "luteps ilon= 2" ), SEE( "LutEpsilon" ), SET( "LutEpsilon=-1" ),
      GET( "LutEpsilon" ), CLEAR( "LutInterp,LutEpsilon" ),
      SEE( "LutInterp" ), SEE( "LutEpsilon" ),
      SEE( "Nout" ), SEE( "TranInverse" ), GET( "Class" ), SET( "Zoom=2" ),
   } },
#define POLY_OPS \
      SEE( "IterInverse" ), CYCLE( "IterInverse", "IterInverse=0" ), \
      SET( "IterInverse=7" ), SEE( "IterInverse" ), SET( "IterInverse=x" ), \
      SEE( "NiterInverse" ), CYCLE( "NiterInverse", "NiterInverse=9" ), \
      SET( "NiterInverse=-1" ), SEE( "NiterInverse" ), SET( "NiterInverse=0" ), \
      SEE( "NiterInverse" ), SET( "NiterInverse=2.5" ), \
      SEE( "TolInverse" ), CYCLE( "TolInverse", "TolInverse=1.0E-9" ), \
      SET( "TolInverse=0" ), SET( "TolInverse=-2.5" ), SET( "TolInverse=nan" ), \
      SET( "TolInverse=inf" ), SEE( "TolInverse" ), \
      CLEAR( "IterInverse,NiterInverse,TolInverse" ), SEE( "IterInverse" ), \
      SEE( "NiterInverse" ), SEE( "TolInverse" ), SEE( "TranInverse" ), \
      GET( "Class" ), SET( "Zoom=2" )
   { "polymap", "polymap", { POLY_OPS } },
   { "polymap_both", "polymap_both", { POLY_OPS } },
   { "polymap_2_1", "polymap_2_1", {
      SEE( "IterInverse" ), SET( "IterInverse=1" ), SEE( "IterInverse" ),
      SET( "IterInverse=0" ), SEE( "IterInverse" ),
   } },
   { "chebymap", "chebymap", { POLY_OPS } },
   { "chebymap_both", "chebymap_both", { POLY_OPS } },
   { "sphmap", "sphmap", {
      SEE( "UnitRadius" ), CYCLE( "UnitRadius", "UnitRadius=1" ),
      SET( "UnitRadius=-3" ), SEE( "UnitRadius" ), SET( "UnitRadius=0" ),
      SEE( "UnitRadius" ), SET( "UnitRadius=yes" ),
      SEE( "PolarLong" ), CYCLE( "PolarLong", "PolarLong=1.25" ),
      SET( " polarlong = -7.5e1 " ), SEE( "PolarLong" ), SET( "PolarLong=" ),
      CLEAR( "UnitRadius,PolarLong" ), SEE( "UnitRadius" ), SEE( "PolarLong" ),
      SEE( "Nin" ), SEE( "Nout" ), GET( "Class" ), SET( "Zoom=2" ),
   } },
/* An unset Seed reads as a value chosen at random, so it is only tested. */
   { "mathmap", "mathmap", {
      SEE( "SimpFI" ), CYCLE( "SimpFI", "SimpFI=1" ), SET( "SimpFI=-4" ),
      SEE( "SimpFI" ), SET( "SimpFI=0" ), SEE( "SimpFI" ),
      SEE( "SimpIF" ), CYCLE( "SimpIF", "SimpIF=1" ), SET( "SimpIF=12" ),
      SEE( "SimpIF" ), SET( "SimpIF=1.0" ),
      TEST( "Seed" ), SET( "Seed=1234" ), SEE( "Seed" ), SET( "Seed=-99" ),
      SEE( "Seed" ), SET( "Seed=x" ), CLEAR( "Seed" ), TEST( "Seed" ),
      CLEAR( "SimpFI,SimpIF" ), SEE( "SimpFI" ), SEE( "SimpIF" ),
      SEE( "TranInverse" ), GET( "Class" ), SET( "Zoom=2" ),
   } },
   { "pcdmap", "pcdmap", {
      SEE( "Disco" ), CYCLE( "Disco", "Disco=2.5E-4" ), SET( " disco = -1 " ),
      SEE( "Disco" ), SEE( "PcdCen" ), SEE( "PcdCen(1)" ), SEE( "PcdCen(2)" ),
      SET( "PcdCen(2)=7.5" ), SEE( "PcdCen(1)" ), SEE( "PcdCen(2)" ),
      SEE( "PcdCen" ), CLEAR( "PcdCen(2)" ), SEE( "PcdCen(2)" ),
      SET( "PcdCen=-3.25" ), SEE( "PcdCen(1)" ), SEE( "PcdCen(2)" ),
      CLEAR( "PcdCen" ), SEE( "PcdCen(1)" ), SEE( "PcdCen(2)" ),
      SET( "PcdCen(1)=4" ), SEE( "PcdCen" ),
      SET( "PcdCen(3)=1" ), SET( "PcdCen(0)=1" ), SET( "PcdCen(-1)=1" ),
      GET( "PcdCen(3)" ), TEST( "PcdCen(0)" ), CLEAR( "PcdCen(3)" ),
      SET( "PcdCen(1)=x" ), SET( "PcdCen()=1" ), GET( "PcdCen(1" ),
      CLEAR( "Disco,PcdCen(1)" ), SEE( "Disco" ), SEE( "PcdCen(1)" ),
      GET( "Class" ), SET( "Zoom=2" ),
   } },
   { "grismmap", "grismmap", {
      SEE( "GrismNR" ), CYCLE( "GrismNR", "GrismNR=1.5" ),
      SEE( "GrismNRP" ), CYCLE( "GrismNRP", "GrismNRP=-0.25" ),
      SEE( "GrismWaveR" ), CYCLE( "GrismWaveR", "GrismWaveR=6.5E-7" ),
      SEE( "GrismAlpha" ), CYCLE( "GrismAlpha", "GrismAlpha=0.1" ),
      SEE( "GrismG" ), CYCLE( "GrismG", "GrismG=3.0E5" ),
      SEE( "GrismM" ), CYCLE( "GrismM", "GrismM=2" ), SET( "GrismM=2.75" ),
      SEE( "GrismM" ), SET( "GrismM=-3.5" ), SEE( "GrismM" ),
      SEE( "GrismEps" ), CYCLE( "GrismEps", "GrismEps=0.01" ),
      SEE( "GrismTheta" ), CYCLE( "GrismTheta", "GrismTheta=0.2" ),
      SET( "GrismNR=x" ), SET( " grismg = 1E3 " ), SEE( "GrismG" ),
      CLEAR( "GrismG,GrismM" ), SEE( "GrismG" ), SEE( "GrismM" ),
      GET( "Class" ), SET( "Zoom=2" ),
   } },
/* SplineKx, SplineKy, SplineNx and SplineNy are read-only. C stores a
   negative InvNiter as it is given, and -INT_MAX, its unset value, as
   unset. */
   { "splinemap", "splinemap", {
      SEE( "InvNiter" ), CYCLE( "InvNiter", "InvNiter=12" ),
      SET( "InvNiter=-3" ), SEE( "InvNiter" ), SET( "InvNiter=-2147483647" ),
      SEE( "InvNiter" ), SET( "InvNiter=0" ), SEE( "InvNiter" ),
      SET( "InvNiter=1.5" ),
      SEE( "InvTol" ), CYCLE( "InvTol", "InvTol=1.0E-9" ), SET( "InvTol=-1" ),
      SEE( "InvTol" ),
      SEE( "OutUnit" ), CYCLE( "OutUnit", "OutUnit=1" ), SET( "OutUnit=-6" ),
      SEE( "OutUnit" ),
      SEE( "SplineKx" ), SEE( "SplineKy" ), SEE( "SplineNx" ),
      SEE( "SplineNy" ), SET( "SplineKx=2" ), SET( "splineny= 9" ),
      SET( "SplineNx=" ), SET( "SplineKy" ), CLEAR( "SplineKx" ),
      CLEAR( "splinenx" ), SET( "InvNiter=-3" ),
      GET( "Class" ), SET( "Zoom=2" ),
   } },
   { "splinemap_negative", "splinemap_negative", {
      SEE( "InvNiter" ), SEE( "OutUnit" ), SEE( "InvTol" ),
   } },
/* IntraFlag is a string: the whole of the setting after the "=". */
   { "intramap", "intramap", {
      SEE( "IntraFlag" ), CYCLE( "IntraFlag", "IntraFlag=v1" ),
      SET( "IntraFlag= with spaces " ), SEE( "IntraFlag" ),
      SET( "intraflag=UPPER case" ), SEE( "IntraFlag" ), SET( "IntraFlag=" ),
      SEE( "IntraFlag" ), SETC( "IntraFlag", "a, b=c" ), SEE( "IntraFlag" ),
      SEE( "Nin" ), SEE( "TranForward" ), GET( "Class" ), SET( "Zoom=2" ),
   } },
/* A WcsMap whose third axis is neither its longitude nor its latitude axis.
   C's ClearAttrib looks for "prpjp(%d)", so a ProjP cannot be cleared by
   name. WcsAxis is tested without its index being checked. */
   { "wcsmap", "wcsmap", {
      SEE( "PV2_1" ), CYCLE( "PV2_1", "PV2_1=0.5" ), SET( "PV1_1=2" ),
      SEE( "PV1_1" ), SEE( "PV1_0" ), SEE( "PV1_2" ), SEE( "PV1_3" ),
      SET( " pv2_2 = 1.5 " ), SEE( "PV2_2" ),
      SET( "PV3_0=1" ), SET( "PV4_0=1" ), SET( "PV0_1=1" ), SET( "PV2_99=1" ),
      SET( "PV2_-1=1" ), GET( "PV2_99" ), GET( "PV4_1" ), GET( "PV3_0" ),
      TEST( "PV2_99" ), TEST( "PV3_0" ), TEST( "PV4_1" ), CLEAR( "PV2_99" ),
      CLEAR( "PV3_0" ), CLEAR( "PV4_1" ), SET( "PV2_1=x" ),
      SET( "ProjP(1)=0.25" ), SEE( "ProjP(1)" ), SEE( "PV2_1" ),
      CLEAR( "ProjP(1)" ), SEE( "ProjP(1)" ), CLEAR( "PrPjP(1)" ),
      SEE( "ProjP(1)" ), CLEAR( "PrPjP(99)" ), GET( "ProjP(99)" ),
      SEE( "WcsType" ), SET( "WcsType=4" ), CLEAR( "WcsType" ),
      SEE( "NatLat" ), SEE( "NatLon" ), SET( "NatLat=1" ), CLEAR( "NatLon" ),
      SEE( "WcsAxis(1)" ), SEE( "WcsAxis(2)" ), GET( "WcsAxis(3)" ),
      TEST( "WcsAxis(5)" ), SET( "WcsAxis(1)=2" ), CLEAR( "WcsAxis(1)" ),
      GET( "PVMax(1)" ), GET( "PVMax(2)" ), GET( "PVMax(3)" ),
      GET( "PVMax(4)" ), TEST( "PVMax(1)" ), SET( "PVMax(1)=3" ),
      CLEAR( "PV2_1,PV2_2" ), SEE( "PV2_1" ), SEE( "PV2_2" ),
      GET( "Class" ), SET( "Zoom=2" ),
   } },
/* WinMap's attribute functions pass every name to the Mapping class. */
   { "winmap", "winmap", {
      SEE( "Nin" ), SEE( "IsLinear" ), SEE( "Invert" ), GET( "Class" ),
      SET( "Zoom=2" ), GET( "Shift" ), CLEAR( "Scale" ),
   } },
/* A conic, whose native latitude is its PV2_1. */
   { "wcsmap_coe", "wcsmap_coe", {
      SEE( "WcsType" ), SEE( "NatLat" ), SEE( "NatLon" ), SEE( "PV1_1" ),
      SEE( "PV1_2" ), SEE( "PV2_1" ), SET( "PV2_1=30" ), SEE( "NatLat" ),
      SEE( "PV1_2" ), GET( "PVMax(1)" ), GET( "PVMax(2)" ),
   } },
};

/* The transformation of the IntraMap case: forward y = 2x, inverse x = y/2. */
static void Double( AstMapping *map, int npoint, int ncoord_in,
                    const double *ptr_in[], int forward, int ncoord_out,
                    double *ptr_out[] ) {
   int i;
   (void) map;
   (void) ncoord_in;
   (void) ncoord_out;
   for( i = 0; i < npoint; i++ ) {
      ptr_out[ 0 ][ i ] = ( ptr_in[ 0 ][ i ] == AST__BAD ) ? AST__BAD :
                          ( forward ? 2.0*ptr_in[ 0 ][ i ] : 0.5*ptr_in[ 0 ][ i ] );
   }
}

static AstObject *make( const char *id ) {
   double shifts[ 2 ] = { 1.5, -2.5 };
   if( !strcmp( id, "unitmap" ) ) return (AstObject *) astUnitMap( 2, " " );
   if( !strcmp( id, "shiftmap" ) ) return (AstObject *) astShiftMap( 2, shifts, " " );
   if( !strcmp( id, "permmap_2_3" ) ) {
      int inperm[ 2 ] = { 1, 2 };
      int outperm[ 3 ] = { 1, 2, -1 };
      double constants[ 1 ] = { 7.5 };
      return (AstObject *) astPermMap( 2, inperm, 3, outperm, constants, " " );
   }
   if( !strcmp( id, "matrixmap" ) ) {
      double matrix[ 4 ] = { 1.0, 2.0, 3.0, 4.0 };
      return (AstObject *) astMatrixMap( 2, 2, 0, matrix, " " );
   }
   if( !strcmp( id, "cmpmap_series" ) ) {
      double matrix[ 4 ] = { 2.0, 0.0, 0.0, 0.5 };
      AstMapping *shift = (AstMapping *) astShiftMap( 2, shifts, " " );
      AstMapping *mat = (AstMapping *) astMatrixMap( 2, 2, 0, matrix, " " );
      AstObject *result = (AstObject *) astCmpMap( shift, mat, 1, " " );
      shift = astAnnul( shift );
      mat = astAnnul( mat );
      return result;
   }
   if( !strcmp( id, "zoommap" ) ) return (AstObject *) astZoomMap( 2, 3.0, " " );
   if( !strcmp( id, "lutmap" ) ) {
      double lut[ 5 ] = { 1.0, 2.0, 4.0, 8.0, 16.0 };
      return (AstObject *) astLutMap( 5, lut, 0.0, 1.0, " " );
   }
   if( !strcmp( id, "polymap" ) ) {
      double f[ 8 ] = { 1.0, 1, 1, 0,  1.0, 2, 0, 1 };
      return (AstObject *) astPolyMap( 2, 2, 2, f, 0, NULL, " " );
   }
   if( !strcmp( id, "polymap_both" ) ) {
      double f[ 8 ] = { 1.0, 1, 1, 0,  1.0, 2, 0, 1 };
      return (AstObject *) astPolyMap( 2, 2, 2, f, 2, f, " " );
   }
   if( !strcmp( id, "polymap_2_1" ) ) {
      double f[ 8 ] = { 1.0, 1, 1, 0,  1.0, 1, 0, 1 };
      return (AstObject *) astPolyMap( 2, 1, 2, f, 0, NULL, " " );
   }
   if( !strcmp( id, "chebymap" ) ) {
      double f[ 12 ] = { 1.0, 1, 1, 0,  1.0, 2, 0, 1,  0.25, 2, 1, 1 };
      double lf[ 2 ] = { 0.0, -1.0 }, uf[ 2 ] = { 1.0, 2.0 };
      return (AstObject *) astChebyMap( 2, 2, 3, f, 0, NULL, lf, uf, NULL,
                                        NULL, " " );
   }
   if( !strcmp( id, "chebymap_both" ) ) {
      double f[ 8 ] = { 1.0, 1, 1, 0,  1.0, 2, 0, 1 };
      double lf[ 2 ] = { 0.0, -1.0 }, uf[ 2 ] = { 1.0, 2.0 };
      return (AstObject *) astChebyMap( 2, 2, 2, f, 2, f, lf, uf, lf, uf,
                                        " " );
   }
   if( !strcmp( id, "sphmap" ) ) return (AstObject *) astSphMap( " " );
   if( !strcmp( id, "mathmap" ) ) {
      const char *fwd[ 2 ] = { "r=sqrt(x*x+y*y)", "theta=atan2(y,x)" };
      const char *inv[ 2 ] = { "x=r*cos(theta)", "y=r*sin(theta)" };
      return (AstObject *) astMathMap( 2, 2, 2, fwd, 2, inv, " " );
   }
   if( !strcmp( id, "pcdmap" ) ) {
      double cen[ 2 ] = { 0.5, -1.5 };
      return (AstObject *) astPcdMap( 1.0E-5, cen, " " );
   }
   if( !strcmp( id, "grismmap" ) ) return (AstObject *) astGrismMap( " " );
   if( !strcmp( id, "splinemap" ) || !strcmp( id, "splinemap_negative" ) ) {
      double tx[ 8 ] = { 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0 };
      double ty[ 6 ] = { 0.0, 0.0, 0.0, 2.0, 2.0, 2.0 };
      double cu[ 12 ] = { 0.0, 0.1, 0.2, 0.3, 0.4, 0.5,
                          0.6, 0.7, 0.8, 0.9, 1.0, 1.1 };
      double cv[ 12 ] = { 1.0, 1.5, 2.0, 2.5, 3.0, 3.5,
                          4.0, 4.5, 5.0, 5.5, 6.0, 6.5 };
      return (AstObject *) astSplineMap( 3, 2, 4, 3, tx, ty, cu, cv,
                                         !strcmp( id, "splinemap" ) ? " " :
                                         "InvNiter=-2,OutUnit=1" );
   }
   if( !strcmp( id, "intramap" ) ) return (AstObject *) astIntraMap( "double", 1, 1, " " );
   if( !strcmp( id, "winmap" ) ) {
      double ina[ 2 ] = { 0.0, 1.0 }, inb[ 2 ] = { 2.0, 5.0 };
      double outa[ 2 ] = { -1.0, 0.5 }, outb[ 2 ] = { 1.0, 2.5 };
      return (AstObject *) astWinMap( 2, ina, inb, outa, outb, " " );
   }
   if( !strcmp( id, "wcsmap" ) ) return (AstObject *) astWcsMap( 3, AST__AZP, 1, 2, " " );
   if( !strcmp( id, "wcsmap_coe" ) ) {
      return (AstObject *) astWcsMap( 2, AST__COE, 1, 2, "PV2_1=45" );
   }
   if( !strcmp( id, "shiftmap_inverted" ) ) {
      AstShiftMap *map = astShiftMap( 2, shifts, " " );
      astInvert( map );
      return (AstObject *) map;
   }
   fprintf( stderr, "unknown object %s\n", id );
   exit( 1 );
}

/* The Rust name of an error status. */
static const char *code_name( int status ) {
   switch( status ) {
      case AST__BADAT: return "Badat";
      case AST__NOWRT: return "Nowrt";
      case AST__ATTIN: return "Attin";
      case AST__AXIIN: return "Axiin";
      case AST__OPT: return "Opt";
      case AST__BADOC: return "Badoc";
      case AST__BADUN: return "Badun";
      case AST__INTER: return "Inter";
      case AST__SCSIN: return "Scsin";
      case AST__DTERR: return "Dterr";
      case AST__ILOST: return "Ilost";
      case AST__PLFMT: return "Plfmt";
      case AST__GRFER: return "Grfer";
      case AST__ATGER: return "Atger";
      case AST__ATSER: return "Atser";
      case AST__BDFTS: return "Bdfts";
      case AST__UNFER: return "Unfer";
      case AST__BADIN: return "Badin";
      case AST__OBJIN: return "Objin";
      case AST__FRMIN: return "Frmin";
      case AST__INNCO: return "Innco";
      case AST__NOFTS: return "Nofts";
      case AST__ZOOMI: return "Zoomi";
      default:
         fprintf( stderr, "status %d has no name in code_name\n", status );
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
      } else if( c == '\r' ) {
         fputs( "\\r", stdout );
      } else if( c == '\t' ) {
         fputs( "\\t", stdout );
      } else if( c < 0x20 || c == 0x7f ) {
         printf( "\\x%02x", c );
      } else {
         putchar( c );
      }
   }
   putchar( '"' );
}

static char dumpbuf[ 1 << 20 ];
static void sink( const char *line ) {
   strncat( dumpbuf, line, sizeof( dumpbuf ) - strlen( dumpbuf ) - 2 );
   strcat( dumpbuf, "\n" );
}

/* Print the Native dump of an object as a Rust raw string. */
static void dump( AstObject *obj ) {
   AstChannel *ch = astChannel( NULL, sink, " " );
   dumpbuf[ 0 ] = '\0';
   astWrite( ch, obj );
   ch = astAnnul( ch );
   printf( "r###\"%s\"###", dumpbuf );
}

/* Print the outcome of the operation just applied: the error if there was
   one, and otherwise what "ok" prints. */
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
   int status = 0;
   size_t c;
   astWatch( &status );
   astIntraReg( "double", 1, 1, Double, AST__SIMPFI | AST__SIMPIF,
                "Double the value", "AST test suite", "starlink-ast" );

   printf( "// Generated by tools/oracle_fixtures/mapping_attr_strings_probe.c against\n"
           "// the C library at the submodule pin. Do not edit.\n\n"
           "use starlink_ast::error::ErrorCode as E;\n\n"
           "/// One operation on a case's object.\n"
           "#[derive(Debug, Clone, Copy, PartialEq)]\n"
           "pub enum Op {\n"
           "    /// `astSet( obj, \"%%s\", settings )`.\n"
           "    Set(&'static str),\n"
           "    /// `astSetC( obj, name, value )`.\n"
           "    SetC(&'static str, &'static str),\n"
           "    /// `astGetC( obj, name )`.\n"
           "    Get(&'static str),\n"
           "    /// `astTest( obj, name )`.\n"
           "    Test(&'static str),\n"
           "    /// `astClear( obj, names )`.\n"
           "    Clear(&'static str),\n"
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
           "/// A case: the Mapping as Native text, the operations with C's\n"
           "/// outcomes, and the Native dump afterwards.\n"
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
      AstObject *obj = make( ac->object );
      if( !astOK ) {
         fprintf( stderr, "case %s: cannot make the object\n", ac->name );
         return 1;
      }
      printf( "    Case {\n        name: " );
      rs( ac->name );
      printf( ",\n        object: " );
      dump( obj );
      printf( ",\n        ops: &[\n" );
      for( op = ac->ops; op->kind != OP_END; op++ ) {
         const char *value;
         int flag;
         printf( "            (" );
         fflush( stdout );
         switch( op->kind ) {
            case OP_SET:
               printf( "Op::Set(" ); rs( op->a ); printf( "), " );
               astSet( obj, "%s", op->a );
               if( !failed() ) printf( "Out::Done" );
               break;
            case OP_SETC:
               printf( "Op::SetC(" ); rs( op->a ); printf( ", " );
               rs( op->b ); printf( "), " );
               astSetC( obj, op->a, op->b );
               if( !failed() ) printf( "Out::Done" );
               break;
            case OP_GET:
               printf( "Op::Get(" ); rs( op->a ); printf( "), " );
               value = astGetC( obj, op->a );
               if( !failed() ) {
                  printf( "Out::Value(" ); rs( value ); printf( ")" );
               }
               break;
            case OP_TEST:
               printf( "Op::Test(" ); rs( op->a ); printf( "), " );
               flag = astTest( obj, op->a );
               if( !failed() ) printf( "Out::Flag(%s)", flag ? "true" : "false" );
               break;
            default:
               printf( "Op::Clear(" ); rs( op->a ); printf( "), " );
               astClear( obj, op->a );
               if( !failed() ) printf( "Out::Done" );
               break;
         }
         printf( "),\n" );
      }
      printf( "        ],\n        dump: " );
      dump( obj );
      printf( ",\n    },\n" );
      obj = astAnnul( obj );
   }
   printf( "];\n" );
   return astOK ? 0 : 1;
}
