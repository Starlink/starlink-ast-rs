/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* stcx_unit_list_probe -- what the unit mapper makes of a per-axis unit
 * list such as "deg deg", which the STC-X Box, Circle, Coord2VecInterval,
 * Ellipse and Polygon readers pass to it whole (xmlchan.c).
 *
 * Prints, for astUnitMapper( "deg deg", "rad" ) and astUnitMapper( "deg",
 * "rad" ), the Mapping's class, the values 90, 2 and 1 transformed out of
 * place, and the Mapping's astShow.  Then reads each STC-X file named on
 * the command line through astXmlChan and astShows the Object, as the
 * corpus dumps of teststc-eg7 and teststc-eg8 do.
 *
 * Not a fixture generator; quoted in docs/issues/c-library-quirks.md.
 *
 *   make stcx_unit_list_probe && ./stcx_unit_list_probe \
 *      ../../reference/starlink-ast/ast_tester/fixtures/xml/ivoa/teststc-eg7.xml
 */
#include <stdio.h>
#include "ast.h"

/* Protected entry points (unit.h, object.h), not in the public ast.h. */
extern AstMapping *astUnitMapper_( const char *, const char *, const char *,
                                   char **, int * );
extern AstObject *astMakeId_( AstObject *, int * );

static FILE *fd;

static const char *source( void ) {
   static char line[ 4096 ];
   return fgets( line, sizeof line, fd );
}

static void mapper( const char *in, const char *out ) {
   int status = 0;
   int *old = astWatch( &status );
   astBegin;
   AstMapping *ptr = astUnitMapper_( in, out, NULL, NULL, &status );
   AstMapping *map = ptr ? (AstMapping *) astMakeId_( (AstObject *) ptr, &status ) : NULL;
   printf( "== astUnitMapper( \"%s\", \"%s\" ): status=%d class=%s\n", in, out,
           status, map ? astGetC( map, "Class" ) : "(none)" );
   if( map ) {
      double xin[ 3 ] = { 90.0, 2.0, 1.0 }, xout[ 3 ];
      astTran1( map, 3, xin, 1, xout );
      for( int i = 0; i < 3; i++ ) printf( "  %.17g -> %.17g\n", xin[ i ], xout[ i ] );
      astShow( map );
   }
   astEnd;
   astClearStatus;
   astWatch( old );
}

int main( int argc, char **argv ) {
   mapper( "deg deg", "rad" );
   mapper( "deg", "rad" );
   for( int i = 1; i < argc; i++ ) {
      int status = 0;
      int *old = astWatch( &status );
      fd = fopen( argv[ i ], "r" );
      if( !fd ) {
         perror( argv[ i ] );
         return 1;
      }
      printf( "== %s\n", argv[ i ] );
      astBegin;
      AstXmlChan *chan = astXmlChan( source, NULL, " " );
      AstObject *obj = astRead( chan );
      if( obj ) astShow( obj );
      printf( "status=%d\n", status );
      astEnd;
      fclose( fd );
      astClearStatus;
      astWatch( old );
   }
   return 0;
}
