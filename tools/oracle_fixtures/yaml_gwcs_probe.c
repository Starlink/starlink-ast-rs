/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* yaml_gwcs_probe -- write an Object as ASDF through a YamlChan with the C
 * library, and record what the Object gives at a few points, for
 * check_yamlchan_gwcs.py to compare with what Python's gwcs and astropy
 * make of the document.
 *
 *   ./yaml_gwcs_probe permmap <shape> <prefix>
 *   ./yaml_gwcs_probe native <file.native> <prefix>
 *   ./yaml_gwcs_probe --shapes
 *
 * The first form builds a FrameSet whose Mapping is a PermMap of the named
 * shape (--shapes lists them), between plain Frames; the second reads an
 * Object from a Native file.  Either is written, with a default YamlChan
 * whose YamlEncoding is ASDF, as <prefix>.asdf; a FrameSet's Mapping alone
 * is also written as <prefix>.bare.asdf.
 * <prefix>.values then records, one item to a line:
 *
 *   nin <n>            the number of inputs of the Mapping (for a FrameSet,
 *   nout <n>           from base to current Frame), and of outputs
 *   npoint <n>
 *   indeg <0|1>...     for each input and each output, whether its values
 *   outdeg <0|1>...    are angles, which AST holds in radians and ASDF in
 *                      degrees, so are given here in degrees
 *   in <values>        the input points, axis by axis
 *   fwd <values>       what the forward transformation gives at them
 *   invin <values>     points for the inverse transformation, axis by axis
 *   inv <values>       what the inverse transformation gives at them, or
 *                      "inv none" if the Mapping has no inverse
 *
 * Bad values are written "nan".  The probe exits 0 when both documents
 * are written, 1 when a write returns 0 without an error, and 2 on an
 * error.
 */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ast.h"

#define NPOINT 3
#define MXAXES 8

/* The PermMap shapes: their inputs and outputs, as astPermMap takes them,
   and whether the PermMap is inverted. */
static const struct {
   const char *name;
   int nin;
   int inperm[ 4 ];
   int nout;
   int outperm[ 4 ];
   int useinperm;
   int invert;
} shapes[] = {
   { "one-constant", 2, { 3, 1 }, 3, { 2, -1, 1 }, 1, 0 },
   { "constants-between", 2, { 2, 4 }, 4, { -2, 1, -1, 2 }, 1, 0 },
   { "constants-first", 2, { 3, 4 }, 4, { -1, -2, 1, 2 }, 1, 0 },
   { "constants-last", 2, { 1, 2 }, 4, { 1, 2, -2, -1 }, 1, 0 },
   { "no-inperm", 2, { 0 }, 3, { 2, 1, -1 }, 0, 0 },
   { "more-outputs", 1, { 2 }, 3, { -1, 1, -2 }, 1, 0 },
   { "fewer-outputs", 3, { -2, 2, -1 }, 2, { -1, 2 }, 1, 0 },
   { "all-constant", 2, { -1, -2 }, 2, { -2, -1 }, 1, 0 },
   { "output-beyond-inputs", 1, { 1 }, 2, { 1, 3 }, 1, 0 },
   { "one-constant-of-1", 1, { -2 }, 1, { -1 }, 1, 0 },
   { "one-constant-of-2", 2, { -2, -2 }, 1, { -1 }, 1, 0 },
   { "one-constant-of-3", 3, { -2, -2, -2 }, 1, { -1 }, 1, 0 },
   { "bad-inverse", 2, { 9, 1 }, 3, { 2, -1, 1 }, 1, 0 },
   { "inverted", 2, { 2, 4 }, 4, { -2, 1, -1, 2 }, 1, 1 },
   { "inverted-fewer-outputs", 3, { -2, 2, -1 }, 2, { -1, 2 }, 1, 1 },
   { "drop", 3, { 1, -1, 2 }, 2, { 1, 3 }, 1, 0 },
   { "swap", 2, { 2, 1 }, 2, { 2, 1 }, 1, 0 },
};
#define NSHAPE ( (int) ( sizeof( shapes )/sizeof( shapes[ 0 ] ) ) )

/* Write "obj" as ASDF to "file"; return what astWrite returns, or -1 on
   an error, which is then cleared. */
static int write_asdf( AstObject *obj, const char *file ){
   AstYamlChan *ch;
   int nobj;

   ch = astYamlChan( NULL, NULL, "YamlEncoding=ASDF" );
   astSetC( ch, "SinkFile", file );
   nobj = astWrite( ch, obj );
   astAnnul( ch );
   if( !astOK ) {
      astClearStatus;
      return -1;
   }
   return nobj;
}

/* Write a line "<key> <values>", bad values as "nan". */
static void put_values( FILE *fd, const char *key, int n, const double *v ){
   int i;
   fputs( key, fd );
   for( i = 0; i < n; i++ ) {
      if( v[ i ] == AST__BAD || isnan( v[ i ] ) ) {
         fputs( " nan", fd );
      } else {
         fprintf( fd, " %.17g", v[ i ] );
      }
   }
   fputc( '\n', fd );
}

/* Set "deg[i]" non-zero for each axis of "frm" that holds an angle. */
static void angle_axes( AstFrame *frm, int naxes, int *deg ){
   char attr[ 40 ];
   const char *unit;
   int i;
   for( i = 0; i < naxes; i++ ) {
      sprintf( attr, "InternalUnit(%d)", i + 1 );
      unit = frm ? astGetC( frm, attr ) : NULL;
      deg[ i ] = ( unit && !strcmp( unit, "rad" ) );
   }
}

/* Record what "map" gives at the probe's points. "infrm" and "outfrm"
   are the Frames of its inputs and outputs, or NULL. */
static int write_values( AstMapping *map, AstFrame *infrm, AstFrame *outfrm,
                         const char *file ){
   FILE *fd;
   double in[ MXAXES*NPOINT ];
   double fwd[ MXAXES*NPOINT ];
   double invin[ MXAXES*NPOINT ];
   double inv[ MXAXES*NPOINT ];
   double work[ MXAXES*NPOINT ];
   int indeg[ MXAXES ];
   int outdeg[ MXAXES ];
   int i;
   int j;
   int nin;
   int nout;

   nin = astGetI( map, "Nin" );
   nout = astGetI( map, "Nout" );
   if( nin > MXAXES || nout > MXAXES ) return 2;
   angle_axes( infrm, nin, indeg );
   angle_axes( outfrm, nout, outdeg );

/* Pixel-like inputs, or angles in degrees for an angle axis. */
   for( i = 0; i < nin; i++ ) {
      for( j = 0; j < NPOINT; j++ ) {
         in[ i*NPOINT + j ] = indeg[ i ] ? 10.0 + 7.5*j + 3.0*i :
                                           0.25 + 0.5*j + 0.25*i;
         work[ i*NPOINT + j ] = indeg[ i ] ? in[ i*NPOINT + j ]*AST__DD2R :
                                             in[ i*NPOINT + j ];
      }
   }
   astTranN( map, NPOINT, nin, NPOINT, work, 1, nout, NPOINT, fwd );
   for( i = 0; i < nout*NPOINT; i++ ) {
      if( outdeg[ i/NPOINT ] && fwd[ i ] != AST__BAD ) fwd[ i ] *= AST__DR2D;
   }

/* Points for the inverse: the forward results where they are good, so
   that the inverse of a non-linear Mapping is evaluated where it is
   defined, and small numbers otherwise. */
   for( i = 0; i < nout*NPOINT; i++ ) {
      invin[ i ] = ( fwd[ i ] != AST__BAD ) ? fwd[ i ] : 0.5 + 1.25*i;
      work[ i ] = outdeg[ i/NPOINT ] ? invin[ i ]*AST__DD2R : invin[ i ];
   }

   fd = fopen( file, "w" );
   if( !fd ) return 2;
   fprintf( fd, "nin %d\nnout %d\nnpoint %d\n", nin, nout, NPOINT );
   fputs( "indeg", fd );
   for( i = 0; i < nin; i++ ) fprintf( fd, " %d", indeg[ i ] );
   fputs( "\noutdeg", fd );
   for( i = 0; i < nout; i++ ) fprintf( fd, " %d", outdeg[ i ] );
   fputc( '\n', fd );
   put_values( fd, "in", nin*NPOINT, in );
   put_values( fd, "fwd", nout*NPOINT, fwd );
   put_values( fd, "invin", nout*NPOINT, invin );
   if( astGetL( map, "TranInverse" ) ) {
      astTranN( map, NPOINT, nout, NPOINT, work, 0, nin, NPOINT, inv );
      for( i = 0; i < nin*NPOINT; i++ ) {
         if( indeg[ i/NPOINT ] && inv[ i ] != AST__BAD ) inv[ i ] *= AST__DR2D;
      }
      put_values( fd, "inv", nin*NPOINT, inv );
   } else {
      fputs( "inv none\n", fd );
   }
   fclose( fd );
   return astOK ? 0 : 2;
}

int main( int argc, char **argv ){
   AstFrame *frm1;
   AstFrame *frm2;
   AstFrameSet *fs;
   AstMapping *map;
   AstObject *obj = NULL;
   AstChannel *ch;
   AstPermMap *pm;
   char file[ 1024 ];
   double c[ 2 ] = { 7.5, -1.25 };
   int k;
   int nobj;
   int ret;

   if( argc == 2 && !strcmp( argv[ 1 ], "--shapes" ) ) {
      for( k = 0; k < NSHAPE; k++ ) printf( "%s\n", shapes[ k ].name );
      return 0;
   }
   if( argc != 4 ) {
      fprintf( stderr, "usage: %s permmap <shape> <prefix> | native <file> "
               "<prefix> | --shapes\n", argv[ 0 ] );
      return 2;
   }

   astBegin;
   if( !strcmp( argv[ 1 ], "permmap" ) ) {
      for( k = 0; k < NSHAPE; k++ ) {
         if( !strcmp( argv[ 2 ], shapes[ k ].name ) ) break;
      }
      if( k == NSHAPE ) {
         fprintf( stderr, "unknown shape %s\n", argv[ 2 ] );
         return 2;
      }
      pm = astPermMap( shapes[ k ].nin,
                       shapes[ k ].useinperm ? shapes[ k ].inperm : NULL,
                       shapes[ k ].nout, shapes[ k ].outperm, c, " " );
      if( shapes[ k ].invert ) astInvert( pm );
      frm1 = astFrame( astGetI( pm, "Nin" ), "Domain=PIXEL" );
      frm2 = astFrame( astGetI( pm, "Nout" ), "Domain=WORLD" );
      fs = astFrameSet( frm1, " " );
      astAddFrame( fs, AST__BASE, pm, frm2 );
      obj = (AstObject *) fs;
   } else if( !strcmp( argv[ 1 ], "native" ) ) {
      ch = astChannel( NULL, NULL, " " );
      astSetC( ch, "SourceFile", argv[ 2 ] );
      obj = astRead( ch );
      astAnnul( ch );
   }
   if( !obj || !astOK ) {
      fprintf( stderr, "no Object to write\n" );
      return 2;
   }

   snprintf( file, sizeof( file ), "%s.asdf", argv[ 3 ] );
   nobj = write_asdf( obj, file );
   if( nobj != 1 ) return nobj < 0 ? 2 : 1;

   if( astIsAFrameSet( obj ) ) {
      map = astGetMapping( (AstFrameSet *) obj, AST__BASE, AST__CURRENT );
      snprintf( file, sizeof( file ), "%s.bare.asdf", argv[ 3 ] );
      nobj = write_asdf( (AstObject *) map, file );
      if( nobj != 1 ) return nobj < 0 ? 2 : 1;
      frm1 = astGetFrame( (AstFrameSet *) obj, AST__BASE );
      frm2 = astGetFrame( (AstFrameSet *) obj, AST__CURRENT );
   } else {
      map = (AstMapping *) astClone( obj );
      frm1 = NULL;
      frm2 = NULL;
   }

   snprintf( file, sizeof( file ), "%s.values", argv[ 3 ] );
   ret = write_values( map, frm1, frm2, file );
   astEnd;
   return ret;
}
