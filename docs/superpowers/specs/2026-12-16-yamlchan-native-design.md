# YamlChan design: the NATIVE encoding

Project 3 of the three in [`2026-12-11-yamlchan-design.md`](2026-12-11-yamlchan-design.md), which this document sits under and does not repeat.
C citations are `reference/starlink-ast/src/yamlchan.c` at pin `a58d9e63`.

Revision, 2026-12-16, after the build; the text below is otherwise left as approved.
The C round-trip test (`ast_tester/testchanroundtrip.c`, `1b2e691f`) found no XmlChan failure among the 1072 Native fixtures and 75 YamlChan failures in three groups: 19 lost the item after an Object's second `IsA`, which the reading layer appended to that `IsA` (fixed in `9207be24`); 55 lost the last digits of a double, which the writer dropped as rounding error; and one string that looks like a number, `2300.0`, came back as `2300`.
The fix first decided, handing the Channel every scalar's source text, quoted or not, broke 56 fixtures that C read before: PolyMap and ChebyMap write their powers (`PF`, `PI`) and GrismMap its order (`GrmM`) as doubles and read them as integers, and the writer spells a double `2.0`, which the Channel does not read as an integer.
So the rule under "Decided by the user" replaced it, with the user's intent kept: a quoted scalar gives its text and a plain one its value spelled at full precision (`1244193a`, with `37b056e8` keeping the text of an item's first value only), and the NATIVE writer writes every significant digit (`91e1655f`); the integer items are a question for the maintainer.
C's test then passes every fixture with an empty expected-failure table.
The C capture found three more defects, fixed in C: a crash loading a YamlChan dump with a long item name (`97075067`), a crash on an untagged mapping as an item's value, now `AST__BADIN` (`f1061cc8`), and a 64-bit integer above an `int` read as a double (`fb22aae3`); `2fcc107d` corrects the test's report.
The pin is `fb22aae3`.
Both open points are settled: C reads back the duplicate item name (`Inv` of a RateMap, case `duplicate-name-ratemap`), and a double survives the round trip bit for bit once `91e1655f` writes all its digits.
The reader feeds the Channel's own Native reader the items it decodes, as C's `GetNextData` does, rather than building a `Node` of its own, since C reports some errors partway through an Object; under "Reading", an item's value is no longer always `astMapGet0C`'s string.
A NATIVE document is one mapping deeper than its Objects, so `MAX_YAML_NESTING` refuses Objects nested past `MAX_NATIVE_NESTING` before the Native reader's own limit can, and that limit, named under "Constraints", is not reached through a YamlChan.
The port reads a whole Object before loading it, where C loads each class's part as it reaches it, so the oracle case `truncated-in-object` gives C's error but not the warning C gives for an item a nested Object left; it is excluded from the warnings comparison alone (`DOC_WARNINGS_EXCLUDED`), the only exclusion of the project, and the work is the `PLAN.md` row on the order of the errors of a corrupt dump.

Revision, 2026-12-16, after the final review; the revision above is otherwise left as it was written.
Of the 55 failures that lost the last digits of a double, `91e1655f` fixed 50; the other five, with the string `2300.0`, were the six that `1244193a` fixed, so 75 is 19, 6 and 50.
A double survives the round trip bit for bit only if it is finite and not a negative zero: as in a Native dump, an infinite value is written but refused on reading, and a negative zero is written as zero.
The review found a crash and a regression in C, both fixed on the reference branch: an item named `IsA` or `End` whose value is an Object crashed `ReadClassData` (`b224219e`), and a mapping with an item of its own named `SOURCE_TEXT` and a quoted scalar failed to read, ASDF documents too, since `1244193a` (`ebe5f3ce`).
The pin is `7e348462`, the upstream merge of the reference branch.

## Intent

A YamlChan whose `YamlEncoding` is `NATIVE` writes any AST Object as YAML and reads it back, giving the bytes and the Objects the C library gives when built with libyaml.
This makes the class whole: no read or write of a YamlChan fails because the port lacks it.
Matching C is the baseline.

## Goals

- `YamlChan::write` in the NATIVE encoding, for every class the port can dump, byte for byte what C writes.
- `YamlChan::read` in the NATIVE encoding, for every document C reads, giving the Object C gives.
- The encoding default C applies on a read: a document whose tags are Starlink tags is read as NATIVE when `YamlEncoding` is unset (`defenc`, :12558-12565), which the port already detects.
- `test_native_encoding_roundtrip` of `testyamlchan.c` (:500) ported, the last test function of that file without a Rust counterpart.
- A round-trip test in the C library, for XmlChan's NATIVE format and YamlChan's NATIVE encoding: Native text to Object, to XML or YAML, back to Object, to Native text, compared with the first dump, over the Native fixtures of `ast_tester`.
  It lands on the C branch before the port's writer and reader, so that what C does with every fixture is known, and a defect it finds is fixed in C first (the user's decision).
- The `AST__NOYAML` errors "not yet supported by this port" removed, with their `PLAN.md` rows and the temporary-divergence notes in the first design.
- The NATIVE half of the YamlChan section of `guide::channels`, and a `CHANGELOG.md` entry.

## Non-goals

- The libfyaml layout: the port matches the libyaml build.
- Comments in the YAML.
  C's YAML backend writes none, so an item that is not set is not written at all (`StoreYaml0D` :14831 and its siblings return when `set` is zero).
- Any NATIVE behavior C does not have (anchors and aliases for shared Objects, a schema, a version line).

## Anti-goals

- Per-class code.
  NATIVE is a transliteration of the dump, and a class that dumps and loads through `Node` needs nothing more.
- A second tree type.
  The ASDF writer has a KeyMap tree because ASDF is not a transliteration; NATIVE has no such need on the write side.
- Hundreds of YAML fixtures.
  The C capture is a representative set; breadth comes from the round trip over the existing Native fixtures.
- A comparator that normalizes.
  The C captures are compared byte for byte and the round trip compares Native text exactly.

## Constraints

- The project rules of `CLAUDE.md`: no heuristics, no skip modes, named exclusions with companion tests and `PLAN.md` §6 rows, C's construction shape.
- `write` does not mutate the Object, as in project 2.
- A C defect that writes a wrong or unreadable document, or crashes, is fixed in C on the submodule branch `u/timj/yaml-corpus` (commits added only, with a test and a news fragment) and reported; other C behavior is matched and recorded in `docs/issues/c-library-quirks.md`.
- The limits of the first two designs hold: the reader's `MAX_YAML_NESTING` and size limits, and the writer's nesting limit.
  A NATIVE document nests one YAML level per Object level, so the Native reader's own Object nesting limit also applies on the way back to `Node`.
- No new dependency: `libyaml-safer` and the event layer of projects 1 and 2 serve both directions.

## Approaches

1. **Render and parse `Node`** (chosen, approved by the user).
   The writer walks the `Node` tree a class's `to_node` gives and emits YAML events; the reader turns the parsed YAML tree into a `Node` tree and calls `from_node`.
   One writer and one reader serve every class, and the Native renderer, FitsChan's Native encoding and XmlChan's NATIVE format are the precedent.
   Cost: `Node` must carry what C's item protocol carries (set, helpful, the `IsA` boundaries, default Objects); where it does not, `Node`'s consumers are extended, not bypassed.
2. **Port C's item protocol as a trait** (`write_begin`, `write_double`, …, `get_next_data`) and have every class dump through it.
   This is C's shape, but the port collapsed that protocol into `Node` by design, and redoing it for one consumer would touch every class.
3. **A KeyMap tree, as the ASDF writer builds.**
   It would reuse the ASDF emitter, but it duplicates what `Node` holds and adds a second place where item order and set-ness must be kept.

## How C does it, and what the port must reproduce

### Writing

`Write` (:2331-2352) starts a document, starts an anonymous mapping, sets `objectset`, dumps the Object through the inherited Channel machinery, and ends the mapping and the document.
`StartYamlDoc` (:14125-14147) emits the document start with the tag directive `!` bound to the Starlink AST tag prefix (`AST_TAG`, :565) and no ASDF header line.

The item protocol then gives:

| C | YAML |
|---|---|
| `WriteBegin` (:19619) | key = the item name the Object is stored under, or the class name at the top level; value = a mapping tagged with the class name under the AST prefix (`StartYamlMapping` :14150) |
| `WriteInt`, `WriteInt64`, `WriteDouble`, `WriteString` | key and plain or quoted scalar, by `StoreYaml0I`, `StoreYaml0K`, `StoreYaml0D` (`FmtDouble`), `StoreYaml0C` |
| `WriteIsA` (:20090) | key `IsA`, value the class name, written only when an item was written since the last `Begin` or `IsA`, or `Full` is positive |
| `WriteObject` (:20168) | recursion, with the item name as the key and `objectset` set from the item's `set` flag |
| `WriteEnd` (:19810) | mapping end |

Rules the writer must keep:

- `Use` (:15337): a set item is used; an unset item is used when it is helpful and `Full` is not negative, or when `Full` is positive.
- A used scalar that is not set is still not written, because the `StoreYaml0*` functions return on `set == 0`; it does, however, set `write_isa` (:19793-19806).
  So `Full` changes which `IsA` items appear and which default Objects are entered, not which scalars appear.
- Inside an Object entered with `set == 0` (`objectset` zero) no scalar, `IsA` or nested Object is written, but its `Begin` mapping and `End` are, giving an empty tagged mapping.
- The `Comment` attribute has no effect.
- Scalar style: which strings C quotes and how it formats integers, 64-bit integers and doubles are those of the functions above; project 2's emission layer already ports `FmtDouble` and the plain-or-quoted decision for the ASDF path, and the NATIVE path uses the same functions with the arguments `Write*` passes.
- The same item name can occur twice in one Object (a dump writes one section per class, and classes may reuse a name).
  YAML allows the duplicate key on output; the writer emits what C emits.

### Reading

`Read` parses the document into the KeyMap tree of project 1 and, for the NATIVE encoding, offers each top-level entry to `ReadNative` (:21076-21079, :9288).
`ReadNative` accepts a KeyMap whose class (`GetNativeClass` :4761) begins with the AST tag prefix, and runs the inherited Channel read over it, with `GetNextData` (:4841) as the item source:

- `begin` with the class name, then one item per KeyMap entry in the KeyMap's order, then `end`.
- The entries `ASDFclass`, `PARENT_KM`, `PARENT_INDEX` and `PREVIOUS_KEY` are bookkeeping and are skipped.
- A key made unique by `PutIntoKeyMap`'s `%…%` suffix has the suffix removed; names are lower-cased.
- An entry that is not an Object gives its value as the string `astMapGet0C` returns, whatever type the YAML scalar resolved to; an Object entry starts a nested Object.
- An error is given the context "Error occurred when reading a native AST object."

The port's reader therefore converts the KeyMap tree it already builds into `Node`: each tagged mapping becomes an Object node, each scalar an item whose text is the KeyMap's string conversion of the stored value, `IsA` entries the class boundaries.
`PARENT_KM` becomes a traversal stack, as the first design anticipated.
The string conversion matters: a YAML scalar that resolved to an integer or a double is stored typed and converted back by the KeyMap's rule, not kept as source text, and the conversion the port's KeyMap applies must be C's (project 1's `tree.rs` ported the typing; the conversion back is checked here).

A KeyMap that is not a NATIVE Object (no AST tag, anonymous, or a sequence) gives no Object and no error, and the read moves to the next entry, as in C.

## What `Node` carries

The builder check read the code for this; the plan's first task confirms each point with a test and adds nothing to `Node`.

- **Set and helpful.** `NodeItem.helpful` and `NodeValue::Unset` (`serial/node.rs`) hold the flags, `use_item` (`serial/native_write.rs`) is C's `Use`, and `full_capped` covers Frame and CmpFrame lowering `Full` around their components.
  The Native renderer's `IsA` rule is YamlChan's `WriteIsA` rule, so the NATIVE writer shares it and does not restate it.
- **Default Objects.** No C class writes an Object item unset: every `astWriteObject` call outside the channel classes passes `set = 1`.
  The empty tagged mapping of an Object entered with `set == 0`, and `WriteBegin`'s empty-name branch, are unreachable in C; the writer treats an unset Object item as the Native renderer does, and a comment says why.
- **Integers.** `StoreYaml0I` and `StoreYaml0K` both write a plain decimal, so `NodeValue::Int` serves both.
- **Strings and `IsA`.** `WriteString` passes `quote = 1`, so every string item is single-quoted; `IsA` is plain.
- **Doubles.** `FmtDouble`, ported as `emit.rs` `fmt_double`.
- **Nesting.** The Native reader accepts 130 Object levels and `MAX_YAML_NESTING` is one more, so every Object the Native reader accepts fits the YAML reader.
  The NATIVE writer has no depth limit of its own, as the Native writer has none; `MAX_YAML_WRITE_NESTING` counts ASDF transform levels and does not apply.

## Tests

1. **Round trip over the Native fixtures** (the user's requirement, as XmlChan's NATIVE test does).
   Every `.map`, `.simp` and `.ast` fixture under `tests/fixtures/` (about 1070 files) is read by the Native reader, written by a YamlChan in the NATIVE encoding, read back by a YamlChan, and dumped to Native text, which must equal the dump of the Object first read, exactly.
   A fixture the Native reader itself refuses is not a case; one that reads and fails the round trip goes in a named exclusion list with its reason and a companion test, counted in `PLAN.md` §6.
   An exclusion is allowed only where C's own round-trip test fails the same fixture for the same reason and the maintainer has chosen not to fix it in C; the aim is an empty list.
   The test asserts its exact count of fixtures compared.
2. **A representative C capture**, port-only, in its own directory beside the write oracle.
   A probe in `tools/oracle_fixtures/` writes a set of Objects with C in the NATIVE encoding and records the YAML and the Native dump of what C reads back.
   The set is chosen for coverage of the writer's and reader's branches, not for count, on the order of thirty to forty documents: one Object of each scalar item type, strings that need quoting, a 64-bit integer, bad and extreme doubles, duplicate item names, nested and default Objects, a FrameSet, a CmpMap and CmpFrame tree, a Region, a KeyMap and a Table (whose dumps hold typed entries), a KeyMap string that looks like a number and a 64-bit integer above 2^53, a Channel-family Object including a YamlChan, an Object with `ID` and `Ident`, and each of `Full` = -1, 0 and 1.
   The port must write the same bytes and read each captured document to the same dump.
   A `--check` mode recaptures and compares, as the other oracles have.
3. **Documents C reads that C would not write**: hand-written NATIVE YAML for the reader's branches (an untagged or sequence entry before the Object, a flow-style mapping, keys in other cases, quoted numbers, an item of the wrong kind, a truncated Object, an unknown class), each with C's result or error captured by the probe.
4. **The C test**: `test_native_encoding_roundtrip` in `test_yamlchan.rs` (`test_yamlchan_dump`, :1549, is already ported).
5. **Limits and corrupt input**: the NATIVE reader under `test_nesting_limits.rs` and the YamlChan part of `test_corruptinput.rs`, with a NATIVE document at and past each limit.
6. **Existing gates**: the lib test that every class name matches the class its dump names gains nothing new; `test_c_docs_audit` rows for any public item whose docs change.

## Decisions left to the builder

- Module layout under `channel/yamlchan/` (a `native/` module with `write.rs` and `read.rs` is the obvious shape).
- Whether the reader converts the KeyMap tree to `Node` eagerly or pulls items as C does; the results must be the same, and the eager form is simpler unless a C error depends on the order of discovery.
- The exact membership of the representative set, provided each branch named above is reached and the choice is recorded in the oracle's `cases.txt`.

## Open points recorded, not decided here

- Whether C's NATIVE output for an Object with a duplicate item name reads back correctly in C; if it does not, that is a C defect of the kind fixed on the C branch.
- Whether a double survives C's NATIVE round trip bit for bit (`FmtDouble` out, YAML resolution and the KeyMap's string conversion back in); the round-trip test over the fixtures will show it for the port, and the capture for C.
  If C loses bits, the port matches C and the quirk is recorded for the maintainer.

## Decided by the user

- **A string stays a string, and the reader stays lenient.**
  C writes a NATIVE number as a plain scalar and a NATIVE string as a quoted one, which is the right data model for a third-party tool and for the planned JSON schema.
  C's reading layer resolves a scalar to a typed value before the encoding is known to want one, so a string item whose text is `1.0` goes from text to a double and back to text, and comes back as `1` (inferred from the reading code; the C round-trip test will show it, with `programs/teststcschan/stcschan-test1-doc3-props.ast`, whose KeyMap has such strings).
  The test shows the loss, and the fix, in C first, is that NATIVE reading hands the Channel a quoted scalar's source text, and a plain scalar's typed value spelled as the Channel itself would write it (a double at full precision, so the conversion is exact).
  A numeric item written as `'2'` still reads as 2, since the Channel parses the text for the type the item needs; a string item keeps its exact text.
  A plain scalar is not handed over as source text because PolyMap, ChebyMap and GrismMap write some integer items (`PF`, `PI`, `GrmM`) as doubles and read them as integers: YamlChan writes them `2.0`, which keeps the YAML type a float, and the Channel reads `2`, not `2.0`, as an integer.
  The NATIVE writer writes a double at full precision; the shortening that drops trailing digits stays in the ASDF writer only.
  The ASDF reader is not changed: its reading of a quoted number as a number is defensive and stays, with its quirk entry.
  If the test shows no loss, nothing is changed.
- **Typed scalars are kept typed.**
  Anything else the C round-trip test shows C writing with the wrong YAML type (a number as a string, or a string plain) is a C defect of the same kind and is fixed there.
- **The C round-trip test** reads fixtures already in `ast_tester`; it adds none, and whatever it reads that the distribution tarball does not carry is either left out of the tarball run or the test is skipped there, as the C build's existing tests do (the tarball must not grow by the fixture corpus).
