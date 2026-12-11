/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* stcx_refpos_probe -- what C's STC-X AstroCoordAreaReader makes of a
 * single-point PositionInterval (xmlchan.c, the astFormat calls that give
 * the refra= and refdec= settings).
 *
 * Each case reads an STCResourceProfile whose AstroCoordArea holds a
 * PositionInterval of one FK5 J2000 position and a 1-2 GHz
 * SpectralInterval through astXmlChan, and prints the status, the
 * encapsulated Region's bounds, and the RefRA and RefDec of the SpecFrame
 * in the base and current Frames of the Region's FrameSet, as text and in
 * radians.  Errors go to stderr through astPutErr.
 *
 * Not a fixture generator; quoted in docs/issues/c-library-quirks.md.
 *
 *   make stcx_refpos_probe && ./stcx_refpos_probe
 */
#include <stdio.h>
#include <string.h>
#include "ast.h"

static const char *text;
static int given;

static const char *source( void ) {
   if( given ) return NULL;
   given = 1;
   return text;
}

static const char *doc_fmt =
"<STCResourceProfile xmlns=\"http://www.ivoa.net/xml/STC/stc-v1.20.xsd\">"
"<AstroCoordSystem ID=\"SYS\">"
"<SpaceFrame><Name>Space</Name><FK5><Equinox>J2000.0</Equinox></FK5>"
"<TOPOCENTER/><SPHERICAL coord_naxes=\"2\"/></SpaceFrame>"
"<SpectralFrame><Name>Freq</Name><TOPOCENTER/></SpectralFrame>"
"</AstroCoordSystem>"
"<AstroCoordArea ID=\"AREA\" coord_system_id=\"SYS\">"
"<PositionInterval unit=\"deg\"><Coord2VecInterval>"
"<LoLimit2Vec>%s</LoLimit2Vec><HiLimit2Vec>%s</HiLimit2Vec>"
"</Coord2VecInterval></PositionInterval>"
"<SpectralInterval unit=\"GHz\"><LoLimit>1</LoLimit><HiLimit>2</HiLimit>"
"</SpectralInterval></AstroCoordArea></STCResourceProfile>";

/* Print the RefRA and RefDec lines of a dump, which hold radians. */
static void sink( const char *line ) {
   if( strstr( line, "RefRA" ) || strstr( line, "RefDec" ) ) {
      printf( "    dump:%s\n", line );
   }
}

/* Print the RefRA and RefDec of the SpecFrame on axis 3 of a Frame. */
static void show_ref( const char *what, AstFrame *frm ) {
   int axes[ 1 ] = { 3 };
   AstFrame *spec = astPickAxes( frm, 1, axes, NULL );
   printf( "  %s SpecFrame: RefRA=%s RefDec=%s\n", what,
           astGetC( spec, "RefRA" ), astGetC( spec, "RefDec" ) );
   AstChannel *chan = astChannel( NULL, sink, "Comment=0" );
   astWrite( chan, spec );
}

static void run( const char *pos ) {
   static char buf[ 4096 ];
   int status = 0;
   int *old = astWatch( &status );
   snprintf( buf, sizeof buf, doc_fmt, pos, pos );
   text = buf;
   given = 0;
   printf( "== position %s (deg)\n", pos );
   astBegin;
   AstXmlChan *chan = astXmlChan( source, NULL, " " );
   AstObject *obj = astRead( chan );
   printf( "  astRead: status=%d object=%s\n", status,
           obj ? astGetC( obj, "Class" ) : "(none)" );
   if( obj && astOK ) {
      AstRegion *reg = astGetStcRegion( (AstStc *) obj );
      double lbnd[ 3 ], ubnd[ 3 ];
      astGetRegionBounds( reg, lbnd, ubnd );
      printf( "  %s bounds: %.17g..%.17g %.17g..%.17g %.17g..%.17g\n",
              astGetC( reg, "Class" ), lbnd[ 0 ], ubnd[ 0 ], lbnd[ 1 ],
              ubnd[ 1 ], lbnd[ 2 ], ubnd[ 2 ] );
      AstFrameSet *fs = astGetRegionFrameSet( reg );
      show_ref( "base   ", astGetFrame( fs, AST__BASE ) );
      show_ref( "current", astGetFrame( fs, AST__CURRENT ) );
   }
   astEnd;
   astClearStatus;
   astWatch( old );
}

int main( void ) {
   setvbuf( stdout, NULL, _IONBF, 0 );
   run( "150 -70" );
   run( "30 -70" );
   run( "30 40" );
   run( "80 70" );
   return 0;
}
