/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* assoc_keymap_probe -- capture what the C library does with the KeyMap of
 * associated data an Object may carry (object.c astGetKeyMap): how a Native
 * dump writes it and a Channel reads it back, and what astCopy, astInvert,
 * astSimplify, astEqual, astMapSplit, an XmlChan and a FitsChan's NATIVE
 * encoding do with it.
 *
 * astGetKeyMap is protected, so the probe is compiled with astCLASS defined
 * and gives each Object its KeyMap through it, as yamlchan.c does. Each case
 * prints the Native dump of the Object it starts from, which the Rust test
 * reads to make the same Object, and the result of the operation: another
 * dump, the text another channel writes, or astEqual's answer.
 *
 * Prints Rust source for crates/starlink-ast/tests/assoc_keymap_oracle/cases.rs.
 * Build from reference/starlink-ast/build and run from tools/oracle_fixtures
 * (check_probes_fresh.sh's `protected` recipe):
 *
 *   cc -ffp-contract=off -O3 -DHAVE_CONFIG_H -I. -Isrc -I../src -I.. \
 *      ../../../tools/oracle_fixtures/assoc_keymap_probe.c \
 *      -L. -last -last_pal -last_cminpack -last_err -last_grf_2.0 \
 *      -last_grf_3.2 -last_grf_5.6 -last_grf3d -lyaml -lm \
 *      -Wl,-rpath,$PWD -o ../../../tools/oracle_fixtures/assoc_keymap_probe
 *   ./assoc_keymap_probe > ../../crates/starlink-ast/tests/assoc_keymap_oracle/cases.rs
 */
#include <stdio.h>
#include <string.h>
#include "ast_err.h"
#define astCLASS assoc_keymap_probe
#include "memory.h"
#include "object.h"
#include "keymap.h"
#include "frame.h"
#include "skyframe.h"
#include "specframe.h"
#include "cmpframe.h"
#include "frameset.h"
#include "circle.h"
#include "pointset.h"
#include "pointlist.h"
#include "stcobsdatalocation.h"
#include "zoommap.h"
#include "shiftmap.h"
#include "unitmap.h"
#include "mathmap.h"
#include "cmpmap.h"
#include "channel.h"
#include "xmlchan.h"
#include "fitschan.h"

void astBegin_( void );
void astEnd_( int * );

/* The inherited status, which the protected interface passes explicitly. */
static int status_value = 0;
static int *status = &status_value;

static char text[ 200000 ];

static void sink( const char *line ) {
   strcat( text, line );
   strcat( text, "\n" );
}

/* The Native dump of "obj", in "text". */
static const char *dump( AstObject *obj ) {
   AstChannel *ch;
   text[ 0 ] = 0;
   ch = astChannel( NULL, sink, " ", status );
   astWrite( ch, obj );
   ch = astAnnul( ch );
   return text;
}

/* Print "s" as a Rust string literal. */
static void str( const char *s ) {
   putchar( '"' );
   for( ; *s; s++ ) {
      if( *s == '\n' ) {
         printf( "\\n" );
      } else if( *s == '\t' ) {
         printf( "\\t" );
      } else if( *s == '"' || *s == '\\' ) {
         printf( "\\%c", *s );
      } else {
         putchar( *s );
      }
   }
   putchar( '"' );
}

/* Print one case: its name, the text of the Object it starts from, and the
   result. */
static void put_case_text( const char *name, const char *input, const char *result ) {
   printf( "    (\n        \"%s\",\n        ", name );
   str( input );
   printf( ",\n        " );
   str( result );
   printf( ",\n    ),\n" );
}

/* Print one case: its name, the dump of the Object it starts from, and the
   result. */
static void put_case( const char *name, AstObject *input, const char *result ) {
   static char in[ 200000 ];
   static char out[ 200000 ];
   strcpy( out, result );
   strcpy( in, dump( input ) );
   put_case_text( name, in, out );
}

static const char *read_source;

static const char *next_line( void ) {
   static char line[ 400 ];
   const char *end;
   size_t n;
   if( !*read_source ) return NULL;
   end = strchr( read_source, '\n' );
   n = end - read_source;
   memcpy( line, read_source, n );
   line[ n ] = 0;
   read_source = end + 1;
   return line;
}

/* The Object the dump "dumptext" describes. */
static AstObject *read_text( const char *dumptext ) {
   AstChannel *ch;
   AstObject *obj;
   read_source = dumptext;
   ch = astChannel( next_line, NULL, " ", status );
   obj = astRead( ch );
   ch = astAnnul( ch );
   return obj;
}

/* Give "obj" an associated KeyMap holding the integer "value" under "key". */
static void give_int( AstObject *obj, const char *key, int value ) {
   AstKeyMap *km = astGetKeyMap( obj );
   astMapPut0I( km, key, value, NULL );
   km = astAnnul( km );
}

static AstMapping *zoom_with_keymap( void ) {
   AstMapping *map = (AstMapping *) astZoomMap( 1, 2.0, " ", status );
   give_int( (AstObject *) map, "answer", 42 );
   return map;
}

static AstMapping *mathmap( void ) {
   const char *fwd[] = { "y=sin(x)" };
   const char *inv[] = { "x=asin(y)" };
   return (AstMapping *) astMathMap( 1, 1, 1, fwd, 1, inv, " ", status );
}

int main( void ) {
   AstObject *obj;
   AstObject *res;
   AstMapping *a;
   AstMapping *b;
   AstMapping *split;
   AstKeyMap *km;
   AstChannel *ch;
   AstFitsChan *fc;
   char card[ 81 ];
   int in[ 1 ];
   int *out;

   astWatch( status );
   astBegin_();

   printf( "// Generated by tools/oracle_fixtures/assoc_keymap_probe.c. Do not edit.\n\n" );
   printf( "/// `(case, the Native dump of the Object the case starts from, the result)`.\n" );
   printf( "pub const CASES: &[(&str, &str, &str)] = &[\n" );

/* A Frame whose KeyMap holds an integer: the dump read back and written
   again, and the dump of a copy. */
   obj = (AstObject *) astFrame( 2, " ", status );
   give_int( obj, "answer", 42 );
   put_case( "frame_reread", obj, dump( obj ) );
   res = astCopy( obj );
   put_case( "frame_copy", obj, dump( res ) );

/* An Object whose KeyMap exists but is empty writes none: a dump holding
   an empty KeyMap, made from one holding an entry by removing the entry's
   three lines, reads to an Object that writes no KeyMap. */
   obj = (AstObject *) astFrame( 2, " ", status );
   give_int( obj, "gone", 1 );
   {
      static char edited[ 200000 ];
      char *line;
      char *next;

      (void) dump( obj );
      edited[ 0 ] = 0;
      for( line = text; *line; line = next ) {
         next = strchr( line, '\n' );
         *next++ = 0;
         if( strstr( line, "Key1 =" ) || strstr( line, "Typ1 =" ) ||
             strstr( line, "Val1 =" ) ) continue;
         strcat( edited, line );
         strcat( edited, "\n" );
      }
      res = read_text( edited );
      put_case_text( "frame_empty_keymap", edited, dump( res ) );
   }

/* Classes whose Object part is written by different code. */
   obj = (AstObject *) astSkyFrame( "System=Galactic", status );
   give_int( obj, "answer", 42 );
   put_case( "skyframe_reread", obj, dump( obj ) );
   obj = (AstObject *) astSpecFrame( " ", status );
   give_int( obj, "answer", 42 );
   put_case( "specframe_reread", obj, dump( obj ) );
   obj = (AstObject *) astCmpFrame( astFrame( 1, " ", status ), astFrame( 1, " ", status ), " ", status );
   give_int( obj, "answer", 42 );
   put_case( "cmpframe_reread", obj, dump( obj ) );
   obj = (AstObject *) astFrameSet( astFrame( 2, " ", status ), " ", status );
   give_int( obj, "answer", 42 );
   put_case( "frameset_reread", obj, dump( obj ) );
   {
      double centre[ 2 ] = { 0.0, 0.0 };
      double radius = 1.0;
      obj = (AstObject *) astCircle( astFrame( 2, " ", status ), 1, centre, &radius, NULL, " ", status );
   }
   give_int( obj, "answer", 42 );
   put_case( "circle_reread", obj, dump( obj ) );
   obj = (AstObject *) astKeyMap( " ", status );
   astMapPut0I( (AstKeyMap *) obj, "own", 1, NULL );
   give_int( obj, "answer", 42 );
   put_case( "keymap_reread", obj, dump( obj ) );
   obj = (AstObject *) zoom_with_keymap();
   astSetIdent( obj, "proxy" );
   put_case( "ident_and_keymap", obj, dump( obj ) );

/* Objects a loader reads as a component of a known class rather than
   through a class dispatch: a Frame's FrameSet of variants, a Region's
   FrameSet, and an StcObsDataLocation's observatory position. Each is
   given its KeyMap through a reference shared with the Object that holds
   it. */
   {
      AstFrameSet *fs;
      AstFrameSet *vfs;
      AstFrame *frm;
      fs = astFrameSet( astFrame( 2, "Domain=PIX", status ), " ", status );
      astAddFrame( fs, AST__BASE, astUnitMap( 2, " ", status ), astFrame( 2, " ", status ) );
      astAddVariant( fs, astZoomMap( 2, 2.0, " ", status ), "Two" );
      frm = astGetFrame( fs, AST__CURRENT );
      vfs = astGetFrameVariants( frm );
      give_int( (AstObject *) vfs, "variants", 1 );
      vfs = astAnnul( vfs );
      frm = astAnnul( frm );
      put_case( "frame_variants_reread", (AstObject *) fs, dump( (AstObject *) fs ) );
   }
   {
      double centre[ 2 ] = { 0.0, 0.0 };
      double radius = 1.0;
      AstRegion *reg;
      AstFrameSet *regfs;
      reg = (AstRegion *) astCircle( astFrame( 2, " ", status ), 1, centre, &radius, NULL, " ", status );
      regfs = astGetRegFS( reg );
      astRemapFrame( regfs, AST__CURRENT, astZoomMap( 2, 2.0, " ", status ) );
      give_int( (AstObject *) regfs, "frameset", 1 );
      regfs = astAnnul( regfs );
      put_case( "region_frameset_reread", (AstObject *) reg, dump( (AstObject *) reg ) );
   }
   {
      double centre[ 2 ] = { 0.0, 0.0 };
      double radius = 1.0;
      AstStcObsDataLocation *stc;
      AstPointSet *pset;
      AstPointList *obs;
      double **ptr;
      stc = astStcObsDataLocation( astCircle( astFrame( 2, " ", status ), 1, centre, &radius,
                                              NULL, " ", status ), 0, NULL, " ", status );
      pset = astPointSet( 1, 3, " ", status );
      ptr = astGetPoints( pset );
      ptr[ 0 ][ 0 ] = 1.0;
      ptr[ 1 ][ 0 ] = 2.0;
      ptr[ 2 ][ 0 ] = 3.0;
      obs = astPointList( astFrame( 3, "Domain=GEO", status ), pset, NULL, " ", status );
      give_int( (AstObject *) obs, "obs", 1 );
      astStcSetObs( stc, obs );
      put_case( "stc_obsloc_reread", (AstObject *) stc, dump( (AstObject *) stc ) );
   }

/* A KeyMap holding a Mapping that has a KeyMap of its own. */
   obj = (AstObject *) zoom_with_keymap();
   a = (AstMapping *) astShiftMap( 1, (double[]){ 3.0 }, " ", status );
   give_int( (AstObject *) a, "inner", 7 );
   km = astGetKeyMap( obj );
   astMapPut0A( km, "MAP", a, NULL );
   km = astAnnul( km );
   put_case( "nested_reread", obj, dump( obj ) );

/* Invert keeps it. */
   obj = (AstObject *) zoom_with_keymap();
   res = astCopy( obj );
   astInvert( res );
   put_case( "zoom_invert", obj, dump( res ) );

/* Simplification: a Mapping returned unchanged keeps it, one that is
   replaced does not. */
   obj = (AstObject *) zoom_with_keymap();
   res = (AstObject *) astSimplify( obj );
   put_case( "zoom_simplify_unchanged", obj, dump( res ) );
   obj = (AstObject *) astZoomMap( 1, 1.0, " ", status );
   give_int( obj, "answer", 42 );
   res = (AstObject *) astSimplify( obj );
   put_case( "zoom_simplify_replaced", obj, dump( res ) );
   obj = (AstObject *) astCmpMap( astZoomMap( 1, 2.0, " ", status ),
                                  astShiftMap( 1, (double[]){ 1.0 }, " ", status ), 1, " ", status );
   give_int( obj, "answer", 42 );
   res = (AstObject *) astSimplify( obj );
   put_case( "cmpmap_simplify_merged", obj, dump( res ) );
   obj = (AstObject *) astCmpMap( zoom_with_keymap(), mathmap(), 1, " ", status );
   give_int( obj, "outer", 1 );
   res = (AstObject *) astSimplify( obj );
   put_case( "cmpmap_simplify_unchanged", obj, dump( res ) );
   obj = (AstObject *) astCmpMap( astCmpMap( zoom_with_keymap(), mathmap(), 1, " ", status ),
                                  astUnitMap( 1, " ", status ), 1, " ", status );
   give_int( obj, "outer", 1 );
   res = (AstObject *) astSimplify( obj );
   put_case( "cmpmap_simplify_component_kept", obj, dump( res ) );
   obj = (AstObject *) astCmpMap( zoom_with_keymap(), zoom_with_keymap(), 1, " ", status );
   res = (AstObject *) astSimplify( obj );
   put_case( "cmpmap_simplify_components_merged", obj, dump( res ) );
   obj = (AstObject *) astCmpMap( zoom_with_keymap(), mathmap(), 0, " ", status );
   res = (AstObject *) astSimplify( obj );
   put_case( "parallel_simplify", obj, dump( res ) );

/* Equal does not look at it. */
   a = zoom_with_keymap();
   b = (AstMapping *) astZoomMap( 1, 2.0, " ", status );
   put_case( "equal_with_and_without", (AstObject *) a,
             astEqual( a, b ) ? "true" : "false" );

/* MapSplit of a parallel CmpMap picks out a component. */
   obj = (AstObject *) astCmpMap( zoom_with_keymap(),
                                  astShiftMap( 1, (double[]){ 1.0 }, " ", status ), 0, " ", status );
   give_int( obj, "outer", 1 );
   in[ 0 ] = 0;
   out = astMapSplit( (AstMapping *) obj, 1, in, &split );
   put_case( "mapsplit_component", obj, split ? dump( (AstObject *) split ) : "NULL\n" );
   out = astFree( out );
   obj = (AstObject *) zoom_with_keymap();
   in[ 0 ] = 0;
   out = astMapSplit( (AstMapping *) obj, 1, in, &split );
   put_case( "mapsplit_whole", obj, split ? dump( (AstObject *) split ) : "NULL\n" );
   out = astFree( out );

/* Other channels: an XmlChan and a FitsChan's NATIVE encoding write it as
   a Channel does. */
   obj = (AstObject *) zoom_with_keymap();
   text[ 0 ] = 0;
   ch = (AstChannel *) astXmlChan( NULL, sink, " ", status );
   astWrite( ch, obj );
   ch = astAnnul( ch );
   {
      static char xml[ 200000 ];
      strcpy( xml, text );
      put_case( "xmlchan_write", obj, xml );
   }
   fc = astFitsChan( NULL, NULL, "Encoding=NATIVE", status );
   astWrite( fc, obj );
   astClear( fc, "Card" );
   {
      static char cards[ 200000 ];
      cards[ 0 ] = 0;
      while( astFindFits( fc, "%f", card, 1 ) ) {
         strcat( cards, card );
         strcat( cards, "\n" );
      }
      put_case( "fitschan_native_write", obj, cards );
   }
   fc = astAnnul( fc );

   printf( "];\n" );

   astEnd_( status );
   return astOK ? 0 : 1;
}
