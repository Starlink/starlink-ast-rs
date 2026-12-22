/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* yaml_write_probe -- write through a YamlChan, as ASDF, a FrameSet that
 * ast_tester/testyamlchan.c builds by hand and writes, so that the files of
 * crates/starlink-ast/tests/yamlchan_read_oracle/c_written/ hold the
 * documents the C library writes for them.
 *
 *   ./yaml_write_probe <case> <document.asdf>
 *
 * The cases:
 *
 *   fitswcs-handbuilt   the chain of test_fitswcs_imaging_handbuilt
 *   divide-handbuilt    the divide of test_divide_roundtrip
 *
 * test_divide_roundtrip also writes the divide it reads back; C writes the
 * same document for it as for the divide built by hand.
 *
 * The program exits 0 when the document is written, 1 otherwise.
 *
 * recapture_yamlchan_read_oracle.sh runs it for each document of that
 * directory.
 */
#include <math.h>
#include <stdio.h>
#include <string.h>
#include "ast.h"

/* The FrameSet test_fitswcs_imaging_handbuilt builds. */
static AstFrameSet *fitswcs_handbuilt( void ) {
   AstFrame *pixfrm;
   AstFrameSet *fs;
   AstMapping *map;
   AstMapping *parts[ 8 ];
   AstMapping *tmp;
   AstSkyFrame *skyfrm;
   double ca;
   double cd;
   double cdelt[ 2 ] = { 1.5277777777777777e-05, 1.5277777777777777e-05 };
   double crval[ 2 ] = { 270.0, 64.6023730065 };
   double negcrpix[ 2 ] = { -12099.5, 88700.5 };
   double pc[ 4 ] = { 1.0, 0.0, -0.0, 1.0 };
   double rot[ 9 ];
   double sa;
   double sd;
   int i;

   ca = cos( crval[ 0 ]*AST__DD2R );
   sa = sin( crval[ 0 ]*AST__DD2R );
   cd = cos( crval[ 1 ]*AST__DD2R );
   sd = sin( crval[ 1 ]*AST__DD2R );
   rot[ 0 ] = ca*sd;
   rot[ 1 ] = -sa;
   rot[ 2 ] = ca*cd;
   rot[ 3 ] = sa*sd;
   rot[ 4 ] = ca;
   rot[ 5 ] = sa*cd;
   rot[ 6 ] = -cd;
   rot[ 7 ] = 0.0;
   rot[ 8 ] = sd;

   parts[ 0 ] = (AstMapping *) astShiftMap( 2, negcrpix, " " );
   parts[ 1 ] = (AstMapping *) astMatrixMap( 2, 2, 0, pc, " " );
   parts[ 2 ] = (AstMapping *) astMatrixMap( 2, 2, 1, cdelt, " " );
   parts[ 3 ] = (AstMapping *) astZoomMap( 2, AST__DD2R, " " );
   parts[ 4 ] = (AstMapping *) astWcsMap( 2, AST__TAN, 1, 2, "Invert=1" );
   parts[ 5 ] = (AstMapping *) astSphMap( "Invert=1" );
   parts[ 6 ] = (AstMapping *) astMatrixMap( 3, 3, 0, rot, " " );
   parts[ 7 ] = (AstMapping *) astSphMap( " " );

   map = astClone( parts[ 0 ] );
   for( i = 1; i < 8; i++ ) {
      tmp = (AstMapping *) astCmpMap( map, parts[ i ], 1, " " );
      astAnnul( map );
      map = tmp;
   }
   for( i = 0; i < 8; i++ ) {
      astAnnul( parts[ i ] );
   }

   pixfrm = astFrame( 2, "Domain=PIXEL" );
   skyfrm = astSkyFrame( "System=ICRS" );
   fs = astFrameSet( pixfrm, " " );
   astAddFrame( fs, AST__BASE, map, skyfrm );
   astAnnul( pixfrm );
   astAnnul( skyfrm );
   astAnnul( map );
   return fs;
}

/* The FrameSet test_divide_roundtrip builds. */
static AstFrameSet *divide_handbuilt( void ) {
   AstCmpMap *abmap;
   AstCmpMap *divmap;
   AstCmpMap *t1;
   AstCmpMap *t2;
   AstFrame *frm_in;
   AstFrame *frm_out;
   AstFrameSet *divfs;
   AstMathMap *mm1d;
   AstMapping *divide_mapping;
   AstPermMap *forkmap;
   AstPermMap *intrlvmap;
   AstPermMap *mapa;
   AstPermMap *mapb;
   static const char *fwd1d[] = { "q=p/r" };
   static const char *inv1d[] = { "p", "r" };
   int fork_perm[ 6 ] = { 1, 2, 3, 1, 2, 3 };
   int a_outperm[ 3 ] = { 1, 2, 3 };
   int a_inperm[ 3 ] = { 1, 2, 3 };
   int b_outperm[ 3 ] = { 1, 1, 1 };
   int b_inperm[ 3 ] = { 1, 1, 1 };
   int intrlv_outperm[ 6 ] = { 1, 4, 2, 5, 3, 6 };
   int intrlv_inperm[ 6 ] = { 1, 3, 5, 2, 4, 6 };
   int i;

   forkmap = astPermMap( 3, NULL, 6, fork_perm, NULL, " " );
   mapa = astPermMap( 3, a_inperm, 3, a_outperm, NULL, " " );
   mapb = astPermMap( 3, b_inperm, 3, b_outperm, NULL, " " );
   abmap = astCmpMap( (AstMapping *) mapa, (AstMapping *) mapb, 0, " " );
   mapa = astAnnul( mapa );
   mapb = astAnnul( mapb );
   intrlvmap = astPermMap( 6, intrlv_inperm, 6, intrlv_outperm, NULL, " " );

   divmap = NULL;
   for( i = 0; i < 3 && astOK; i++ ) {
      mm1d = astMathMap( 2, 1, 1, fwd1d, 2, inv1d, "simpfi=0,simpif=0" );
      if( divmap == NULL ) {
         divmap = (AstCmpMap *) mm1d;
      } else {
         AstCmpMap *tmp = astCmpMap( (AstMapping *) divmap, (AstMapping *) mm1d, 0, " " );
         divmap = astAnnul( divmap );
         mm1d = astAnnul( mm1d );
         divmap = tmp;
      }
   }

   t1 = astCmpMap( (AstMapping *) forkmap, (AstMapping *) abmap, 1, " " );
   t2 = astCmpMap( (AstMapping *) t1, (AstMapping *) intrlvmap, 1, " " );
   divide_mapping = (AstMapping *) astCmpMap( (AstMapping *) t2, (AstMapping *) divmap, 1, " " );
   astAnnul( forkmap );
   astAnnul( abmap );
   astAnnul( intrlvmap );
   astAnnul( divmap );
   astAnnul( t1 );
   astAnnul( t2 );

   frm_in = astFrame( 3, "Domain=PIXEL" );
   frm_out = astFrame( 3, "Domain=PROJ" );
   divfs = astFrameSet( frm_in, " " );
   astAddFrame( divfs, AST__BASE, divide_mapping, frm_out );
   astAnnul( frm_in );
   astAnnul( frm_out );
   astAnnul( divide_mapping );
   return divfs;
}

/* Write "obj" as ASDF to the file "path"; 1 if it was written. */
static int write_asdf( AstObject *obj, const char *path ) {
   AstYamlChan *ch;
   int nobj;
   ch = astYamlChan( NULL, NULL, " " );
   astSetC( ch, "SinkFile", path );
   nobj = astWrite( ch, obj );
   astAnnul( ch );
   return nobj == 1;
}

int main( int argc, char **argv ) {
   int ok;
   int status = 0;

   if( argc != 3 ) {
      fprintf( stderr, "usage: %s <case> <document.asdf>\n", argv[ 0 ] );
      return 2;
   }

   astWatch( &status );
   astBegin;
   ok = 0;
   if( !strcmp( argv[ 1 ], "fitswcs-handbuilt" ) ) {
      ok = write_asdf( (AstObject *) fitswcs_handbuilt(), argv[ 2 ] );
   } else if( !strcmp( argv[ 1 ], "divide-handbuilt" ) ) {
      ok = write_asdf( (AstObject *) divide_handbuilt(), argv[ 2 ] );
   } else {
      fprintf( stderr, "%s: no case %s\n", argv[ 0 ], argv[ 1 ] );
   }
   astEnd;
   return ( ok && astOK ) ? 0 : 1;
}
