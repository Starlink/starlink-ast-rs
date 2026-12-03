# Three defects in `stcschan.c`

Found 2026-12-02 while designing the Rust port of StcsChan, in Starlink/ast at `5112313575156ef5d89c8321a1d48967f06a02c1` (`v9.6.0-31-g51123135`, 2026-11-30).
None is reached by `ast_tester/teststcschan.c`, whose documents use Circle, Box and the compound operators and never write an all-sky Region, which is why they have gone unnoticed since the class was written.
Each was found by reading the source and then confirmed by running the program in Appendix A against a cmake build of that commit on Linux x86_64.

| | Defect | Effect | Severity |
|---|---|---|---|
| 1 | `ReadSpaceArgs` stores the PositionInterval upper limits under the lower limits' key | Every document with a PositionInterval fails to read with AST__MPKER; AST cannot read the STC-S it writes for a Box or an Interval | Functional, round trip broken |
| 2 | `GetRegionProps` tests `Negated` before its AllSky branch | AllSky is read but can never be written; a negated NullRegion is refused with a warning | Functional, round trip broken |
| 3 | `Read` formats an error message from a `WordContext` it never initializes | A document whose spatial unit AST does not support for a spherical frame crashes `astRead` with SIGSEGV | Crash on valid input |

## How they were found

The Rust port is written function by function from the C source, and the design for StcsChan asked for a C-oracle corpus covering every shape and every error path of the reader and writer.
An independent review of that design against `stcschan.c` reported that three paths could not be covered because the C itself fails on them.
Each claim was then checked against the source with the line numbers below, and reproduced with a C program linked against the reference library.
The program, its build line and its complete output are in Appendix A; valgrind's report for defect 3 is in Appendix B.

## Defect 1: a PositionInterval cannot be read

### Source

`ReadSpaceArgs` reads the lower limits of a PositionInterval, one per spatial axis, and stores them as the string property `LOLIMIT` and the numeric vector `DLOLIMIT` (`stcschan.c:4914-4915`):

```c
         astMapPut0C( props, "LOLIMIT", prop, NULL );
         astMapPut1D( props, "DLOLIMIT", naxes, vals, NULL );
```

It then reads the upper limits in the same way and stores them as `HILIMIT` and, again, `DLOLIMIT` (`stcschan.c:4936-4937`):

```c
         astMapPut0C( props, "HILIMIT", prop, NULL );
         astMapPut1D( props, "DLOLIMIT", naxes, vals, NULL );
```

So the lower limits are overwritten by the upper limits and no `DHILIMIT` entry is ever made.
`MakeSpaceRegion` reads both vectors with `KeyError` set so that a missing key is an error (`stcschan.c:2035, 2050-2051`):

```c
   astSetKeyError( props, 1 );
   ...
   if( spaceid == POSITION_INTERVAL_ID ) {
      astMapGet1D( props, "DLOLIMIT", naxes, &nval, vec1 );
      astMapGet1D( props, "DHILIMIT", naxes, &nval, vec2 );
```

The second call fails with AST__MPKER, and `astRead` returns NULL.

### Observed

```
== Bug 1a: read a PositionInterval (valid STC-S 1.33)
   ERR (status 233934250): astMapGet1D(KeyMap): No value was found for DHILIMIT in the supplied KeyMap.
   astRead -> NULL, status 233934250 (AST__MPKER)
```

The writer is unaffected, and `GetRegionProps` writes a Box or an Interval as a PositionInterval (`stcschan.c:1570`), so AST cannot read its own output for those classes:

```
== Bug 1b: write a Box as STC-S, then read AST's own output back
   | PositionInterval ICRS TOPOCENTER 10 20 30 40
   astWrite -> 1, status 0
   ERR (status 233934250): astMapGet1D(KeyMap): No value was found for DHILIMIT in the supplied KeyMap.
   astRead -> NULL, status 233934250 (AST__MPKER)
```

The error also surfaces as a KeyMap message rather than an `astRead(StcsChan)` one, so a user sees nothing that points at the document.

### Fix

Store the second vector under `DHILIMIT` at `stcschan.c:4937`.
The property's string form `HILIMIT` is already correct, so written documents do not change.

## Defect 2: AllSky can never be written

### Source

Reading `AllSky` makes a negated NullRegion (`stcschan.c:2060-2061`):

```c
    } else if( spaceid == ALLSKY_ID ) {
       result = (AstRegion *) astNullRegion( frm, NULL, "Negated=1", status );
```

`GetRegionProps`, which the writer calls for every spatial Region, tests for a negated Region first and only then for a negated NullRegion (`stcschan.c:1506-1522`):

```c
   if( astGetNegated( spreg ) ) {
      spaceid = NOT_ID;
      astNegate( spreg );
      ...
      astMapPut0C( spprops, "ID", "Not", NULL );
      ...
      astNegate( spreg );

/* Store properties that are specific to AllSky sub-phrases (i.e. none)... */
   } else if( astIsANullRegion( spreg ) && astGetNegated( spreg ) ) {
      spaceid = ALLSKY_ID;
      astMapPut0C( spprops, "ID", "AllSky", NULL );
```

The second branch requires `Negated` to be true, but every Region with `Negated` true has already taken the first branch, so the AllSky branch is dead code.
A negated NullRegion is instead written as `Not` around a plain NullRegion, which the writer rejects as unsupported.

### Observed

```
== Bug 2a: read AllSky (valid STC-S 1.33)
   astRead -> NullRegion, status 0
   Class NullRegion, Negated 1, Bounded 1
== Bug 2b: write what was read straight back
   astWrite -> 0, status 0
   warning 1: The supplied NullRegion cannot be written out since STC-S does not support NullRegion regions.

== Bug 2c: write a negated NullRegion (all sky) directly
   astWrite -> 0, status 0
   warning 1: The supplied NullRegion cannot be written out since STC-S does not support NullRegion regions.
```

The class documentation says that any Object returned by `astRead` can be written again with `astWrite`; for `AllSky` it cannot.

### Fix

Test for the negated NullRegion before the general `Negated` test, so that the AllSky branch is reached:

```c
   if( astIsANullRegion( spreg ) && astGetNegated( spreg ) ) {
      spaceid = ALLSKY_ID;
      astMapPut0C( spprops, "ID", "AllSky", NULL );
   } else if( astGetNegated( spreg ) ) {
      spaceid = NOT_ID;
      ...
```

## Defect 3: a crash on an unsupported spatial unit

### Source

`Read` declares a word context and never initializes it (`stcschan.c:2581`):

```c
   WordContext con;          /* Context for finding next source word */
```

The only initialization of a `WordContext` is in `ReadProps`, on its own local variable (`stcschan.c:3624`), and that context is freed before `ReadProps` returns.
When the space sub-phrase names a unit that AST does not accept for a spherical frame, `Read` builds its message with `ContextFragment( &con, ... )` (`stcschan.c:2970-2973`):

```c
         } else if( astOK ) {
            astError( AST__BADIN, "astRead(StcsChan): Unsupported "
                      "units (%s) for a spherical co-ordinate system "
                      "within an STC-S description: '%s'.", status,
                      cval, ContextFragment( &con, &fbuf, status ) );
         }
```

`ContextFragment` walks `con->words[]` from `con->next` and appends each non-NULL pointer as a string, so it dereferences whatever the stack held.

### Observed

```
== Bug 3: an unsupported unit for a spherical system
Segmentation fault (core dumped)
```

valgrind (Appendix B) reports "Use of uninitialised value" and then "Invalid read of size 8" in `ContextFragment`, called from `Read`, with the uninitialized value "created by a stack allocation at astRead_".
Whether it crashes or prints garbage depends on the stack contents, so the message is undefined even when the process survives.

The document that triggers it, `Circle ICRS 10 20 1 unit m`, is valid STC-S: the grammar allows `m` as a spatial unit (below).
AST is entitled to refuse it for a spherical frame, but with an error, not a crash.

### Fix

`Read` has no word context at this point: `ReadProps` has consumed the words and freed its context, and the properties are now in the KeyMap.
Either drop the fragment from this message and quote the `UNIT` property alone, which is what the message already names in `%s`, or have `ReadProps` store the fragment around the unit word in the properties KeyMap for `Read` to quote.
The same `con` declaration should go.

## Also observed

Every line the writer produces ends in a space (`PositionInterval ICRS TOPOCENTER 10 20 30 40 ` in defect 1b): `AddItem` appends one after each property value (`stcschan.c:434, 811`).
`teststcschan.c`'s sink strips trailing blanks before comparing, with a comment that this makes the C comparisons behave like the Fortran original's fixed-length string equality, so the behavior is known and is not counted as a defect.
It is noted because a byte-for-byte consumer of the output has to expect it.

## Can this be validated against third-party tooling?

Defects 1 and 2 are about the STC-S language, and both the specification and an independent parser confirm the inputs are valid:

- The IVOA STC-S grammar (Working Draft 1.0, 2013-09-17, section 5.2) lists the space sub-phrase identifiers as PositionInterval, AllSky, Circle, Ellipse, Box, Polygon, Convex and Position, with the productions `PositionInterval [fillfactor <fill>] <frame> [<refpos>] [<flavor>] ...` and `AllSky [fillfactor <fill>] <frame> [<refpos>] [<flavor>]`, and gives the spatial units as `deg, arcmin, arcsec, m, mm, km, AU, pc, kpc, Mpc` (Appendix A's EBNF adds `rad`).
  AST's class documentation cites version 1.30 of the earlier note, whose space sub-phrase has the same identifiers.
- The CDS `stc-s` Rust crate (<https://github.com/cds-astro/cds-stc-rust>, used by MOCPy's `MOC.from_stcs`) parses PositionInterval case-insensitively with lower and upper limits as a list of floats, its unit test using `PositionInterval ICRS GEOCENTER 170 -20 190 10 Resolution 0.0001`, and parses `AllSky` as the first of its geometries (`AllSkyParams::REGION_NAME`, `src/space/common/region.rs`).
  So the documents AST rejects (defect 1) and cannot produce (defect 2) are accepted by an independent implementation.

A semantic cross-check is possible once defect 1 is fixed: read a PositionInterval with AST, rasterize the Region into a Moc with `astAddRegion`, and compare with MOCPy's `MOC.from_stcs` of the same string at the same order.
Aladin also draws STC-S overlays and can show the same strings, which checks the geometry by eye.

Defect 3 is a memory error, not a language question; the tooling that validates it is valgrind or MemorySanitizer, as in Appendix B.
No STC-S tool bears on it beyond confirming that `unit m` is legal input.

## Appendix A: reproducer

Build against a cmake build of the AST source tree in `build/` (the `-last_*` libraries are the build's own; the rpath keeps a conda `libast` from being picked up instead):

```sh
R=/path/to/ast/build
gcc stcs_bugs_probe.c -o probe -I "$R" -L "$R" \
  -Wl,-rpath,"$R" -Wl,--disable-new-dtags \
  -last -last_pal -last_cminpack -last_err \
  -last_grf3d -last_grf_5.6 -last_grf_3.2 -last_grf_2.0 -lyaml -lm
LD_LIBRARY_PATH= stdbuf -o0 ./probe
```

Output (libast 9.6.0, the status 233934250 is AST__MPKER):

```
libast version 9006000

== Bug 1a: read a PositionInterval (valid STC-S 1.33)
   ERR (status 233934250): AST: Error in routine read_doc at line 59 in file stcs_bugs_probe.c.
   ERR (status 233934250): astMapGet1D(KeyMap): No value was found for DHILIMIT in the supplied KeyMap.
   astRead -> NULL, status 233934250 (AST__MPKER)
   warnings: none

== Bug 1b: write a Box as STC-S, then read AST's own output back
   | PositionInterval ICRS TOPOCENTER 10 20 30 40
   astWrite -> 1, status 0
   warnings: none
   ERR (status 233934250): AST: Error in routine read_doc at line 59 in file stcs_bugs_probe.c.
   ERR (status 233934250): astMapGet1D(KeyMap): No value was found for DHILIMIT in the supplied KeyMap.
   astRead -> NULL, status 233934250 (AST__MPKER)
   warnings: none

== Bug 2a: read AllSky (valid STC-S 1.33)
   astRead -> NullRegion, status 0
   warning 1: AST only supports topocentric sky frames, so 'TOPOCENTER' will be used in place of 'UNKNOWNRefPos'.
   Class NullRegion, Negated 1, Bounded 1
== Bug 2b: write what was read straight back
   astWrite -> 0, status 0
   warning 1: The supplied NullRegion cannot be written out since STC-S does not support NullRegion regions.

== Bug 2c: write a negated NullRegion (all sky) directly
   astWrite -> 0, status 0
   warning 1: The supplied NullRegion cannot be written out since STC-S does not support NullRegion regions.

== Bug 3: an unsupported unit for a spherical system (message built from an uninitialized WordContext)
Segmentation fault (core dumped)
```

`stcs_bugs_probe.c`:

```c
#include "ast.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MAXL 64
#define LEN 400

static const char **src_lines;
static int src_i;
static char stored[ MAXL ][ LEN ];
static int nstored;
static const char *stored_ptrs[ MAXL + 1 ];

static const char *source( void ) {
   const char *l = src_lines[ src_i ];
   if ( l ) src_i++;
   return l;
}

static void sink( const char *line ) {
   printf( "   | %s\n", line );
   if ( nstored < MAXL ) {
      strncpy( stored[ nstored ], line, LEN - 1 );
      stored[ nstored ][ LEN - 1 ] = 0;
      nstored++;
   }
}

static void my_puterr( int status, const char *m ) {
   printf( "   ERR (status %d): %s\n", status, m );
}

static void show_warnings( AstStcsChan *ch ) {
   AstKeyMap *w = astWarnings( ch );
   const char *msg;
   char key[ 20 ];
   int i;
   if ( !w ) {
      printf( "   warnings: none\n" );
      return;
   }
   for ( i = 0; ; i++ ) {
      sprintf( key, "Warning_%d", i + 1 );
      if ( !astMapGet0C( w, key, &msg ) ) break;
      printf( "   warning %d: %s\n", i + 1, msg );
   }
   w = astAnnul( w );
}

static AstObject *read_doc( const char **lines, const char *opts ) {
   AstStcsChan *ch;
   AstObject *obj;
   src_lines = lines;
   src_i = 0;
   ch = astStcsChan( source, sink, "%s", opts );
   obj = astRead( ch );
   printf( "   astRead -> %s, status %d%s\n", obj ? astGetC( obj, "Class" ) : "NULL",
           astStatus, astStatus == AST__MPKER ? " (AST__MPKER)" :
           astStatus == AST__BADIN ? " (AST__BADIN)" : "" );
   show_warnings( ch );
   if ( !astOK ) astClearStatus;
   ch = astAnnul( ch );
   return obj;
}

static int write_obj( AstObject *obj, const char *opts ) {
   AstStcsChan *ch;
   int n;
   nstored = 0;
   ch = astStcsChan( NULL, sink, "%s", opts );
   n = astWrite( ch, obj );
   printf( "   astWrite -> %d, status %d\n", n, astStatus );
   show_warnings( ch );
   if ( !astOK ) astClearStatus;
   ch = astAnnul( ch );
   return n;
}

int main( void ) {
   AstSkyFrame *sf;
   AstBox *box;
   AstNullRegion *nr;
   AstObject *obj;
   double p1[ 2 ], p2[ 2 ];
   int i;

   astSetPutErr( my_puterr );
   astBegin;
   printf( "libast version %d\n", astVersion );

   printf( "\n== Bug 1a: read a PositionInterval (valid STC-S 1.33)\n" );
   {
      const char *d[] = { "PositionInterval ICRS 10 20 30 40", NULL };
      obj = read_doc( d, "ReportLevel=3" );
      if ( obj ) obj = astAnnul( obj );
   }

   printf( "\n== Bug 1b: write a Box as STC-S, then read AST's own output back\n" );
   sf = astSkyFrame( "System=ICRS" );
   p1[ 0 ] = 10.0 * AST__DD2R; p1[ 1 ] = 20.0 * AST__DD2R;
   p2[ 0 ] = 30.0 * AST__DD2R; p2[ 1 ] = 40.0 * AST__DD2R;
   box = astBox( sf, 1, p1, p2, NULL, " " );
   write_obj( (AstObject *) box, "ReportLevel=3" );
   for ( i = 0; i < nstored; i++ ) stored_ptrs[ i ] = stored[ i ];
   stored_ptrs[ nstored ] = NULL;
   obj = read_doc( stored_ptrs, "ReportLevel=3" );
   if ( obj ) obj = astAnnul( obj );
   box = astAnnul( box );

   printf( "\n== Bug 2a: read AllSky (valid STC-S 1.33)\n" );
   {
      const char *d[] = { "AllSky ICRS", NULL };
      obj = read_doc( d, "ReportLevel=3" );
      if ( obj ) {
         printf( "   Class %s, Negated %d, Bounded %d\n", astGetC( obj, "Class" ),
                 astGetI( obj, "Negated" ), astGetI( obj, "Bounded" ) );
         printf( "== Bug 2b: write what was read straight back\n" );
         write_obj( obj, "ReportLevel=3" );
         obj = astAnnul( obj );
      }
   }

   printf( "\n== Bug 2c: write a negated NullRegion (all sky) directly\n" );
   nr = astNullRegion( sf, NULL, "Negated=1" );
   write_obj( (AstObject *) nr, "ReportLevel=3" );
   nr = astAnnul( nr );

   printf( "\n== Bug 3: an unsupported unit for a spherical system "
           "(message built from an uninitialized WordContext)\n" );
   {
      const char *d[] = { "Circle ICRS 10 20 1 unit m", NULL };
      obj = read_doc( d, "ReportLevel=3" );
      if ( obj ) obj = astAnnul( obj );
   }

   sf = astAnnul( sf );
   astEnd;
   return 0;
}
```

## Appendix B: valgrind on defect 3

```
$ LD_LIBRARY_PATH= valgrind -q --track-origins=yes ./probe
...
== Bug 3: an unsupported unit for a spherical system (message built from an uninitialized WordContext)
==1495035== Use of uninitialised value of size 8
==1495035==    at 0x4E5E977: ContextFragment (in .../build/libast.so.9.6.0)
==1495035==    by 0x4E6C23A: Read (in .../build/libast.so.9.6.0)
==1495035==    by 0x109732: read_doc (in /tmp/stcsbugs/probe)
==1495035==    by 0x10A17E: main (in /tmp/stcsbugs/probe)
==1495035==  Uninitialised value was created by a stack allocation
==1495035==    at 0x492D963: astRead_ (in .../build/libast.so.9.6.0)
==1495035==
==1495035== Invalid read of size 8
==1495035==    at 0x4E5E977: ContextFragment (in .../build/libast.so.9.6.0)
==1495035==    by 0x4E6C23A: Read (in .../build/libast.so.9.6.0)
==1495035==    by 0x109732: read_doc (in /tmp/stcsbugs/probe)
==1495035==    by 0x10A17E: main (in /tmp/stcsbugs/probe)
==1495035==  Address 0x2028a694f0 is not stack'd, malloc'd or (recently) free'd
==1495035==
==1495035== Process terminating with default action of signal 11 (SIGSEGV): dumping core
==1495035==  Access not within mapped region at address 0x2028A694F0
==1495035==    at 0x4E5E977: ContextFragment (in .../build/libast.so.9.6.0)
==1495035==    by 0x4E6C23A: Read (in .../build/libast.so.9.6.0)
```
