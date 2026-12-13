/* Copyright 2026 Association of Universities for Research in Astronomy (AURA) */
/* SPDX-License-Identifier: LGPL-3.0-or-later */

/* yaml_read_probe -- read one ASDF document through a YamlChan, as the
 * files of crates/starlink-ast/tests/yamlchan_read_oracle/ hold the C
 * library's reading of it.
 *
 *   ./yaml_read_probe <document.asdf>
 *
 * An Object read is written to standard output as a default Channel writes
 * it, and the program exits 0.  A failed read prints the C name of the error
 * code on its first line and then each message astPutErr received after the
 * context message that names this program's call site, one to a line, and
 * the program exits 1.  A read that gives no Object and no error prints
 * "NULL" and exits 1.
 *
 * recapture_yamlchan_read_oracle.sh runs it over that directory.
 */
#include <stdio.h>
#include <string.h>
#include "ast.h"

#define MAXMSG 16
static char messages[ MAXMSG ][ 1024 ];
static int nmsg;
static int nreceived;

static void capture_err( int status_value, const char *message ) {
   (void) status_value;
   nreceived++;
   if( nreceived == 1 && !strncmp( message, "AST: Error", 10 ) ) return;
   if( nmsg < MAXMSG ) {
      snprintf( messages[ nmsg++ ], sizeof messages[ 0 ], "%s", message );
   }
}

static const struct {
   const char *name;
   int code;
} codes[] = {
   { "AST__BADBX", AST__BADBX },
   { "AST__BADNI", AST__BADNI },
   { "AST__BADNO", AST__BADNO },
   { "AST__BASDF", AST__BASDF },
   { "AST__BYAML", AST__BYAML },
   { "AST__INNCO", AST__INNCO },
   { "AST__INTER", AST__INTER },
   { "AST__INTRD", AST__INTRD },
   { "AST__MPGER", AST__MPGER },
   { "AST__MTRMT", AST__MTRMT },
   { "AST__NCPIN", AST__NCPIN },
   { "AST__NOMEM", AST__NOMEM },
   { "AST__ZOOMI", AST__ZOOMI },
};

int main( int argc, char **argv ) {
   AstYamlChan *ch;
   AstChannel *out;
   AstObject *obj;
   size_t i;
   int code, j;

   if( argc != 2 ) {
      fprintf( stderr, "usage: yaml_read_probe <document.asdf>\n" );
      return 2;
   }
   astBegin;
   ch = astYamlChan( NULL, NULL, " " );
   astSetC( ch, "SourceFile", argv[ 1 ] );
   astSetPutErr( capture_err );
   obj = astRead( ch );
   astSetPutErr( NULL );
   code = astStatus;
   astClearStatus;
   if( code ) {
      for( i = 0; i < sizeof codes / sizeof codes[ 0 ]; i++ ) {
         if( codes[ i ].code == code ) break;
      }
      if( i < sizeof codes / sizeof codes[ 0 ] ) {
         printf( "%s\n", codes[ i ].name );
      } else {
         printf( "%d\n", code );
      }
      for( j = 0; j < nmsg; j++ ) printf( "%s\n", messages[ j ] );
      astEnd;
      return 1;
   }
   if( !obj ) {
      printf( "NULL\n" );
      astEnd;
      return 1;
   }
   out = astChannel( NULL, NULL, " " );
   astWrite( out, obj );
   astEnd;
   return 0;
}
