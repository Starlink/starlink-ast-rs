# XmlChan design: the NATIVE and QUOTED formats

Status: approved by the user 2026-12-09, after the builder check and the revision it led to the same day.

Revision, 2026-12-09, after the implementation: the build corrected the design in these places, and the text below is otherwise left as approved.
The corpus has no `<name>.<setting>.native` files; each `<name>.<setting>.xml` is read back and its dump compared with `<name>.native`.
The indented example in "Background" is the QUOTED output, `frameset.quoted.xml`; the NATIVE indented text is `frameset.indent.xml`.
A top-level Axis, SkyAxis or PointSet is refused as a divergence of the port, which has no `AnyObject` for them, not as a rejection C makes.
`FindIVOAClass` needs a namespace URI holding one of its four substrings (`STC`, `stc`, `IVOA`, `ivoa`), not one of each pair.
The loader table has 69 names, not 70, the `#define LOAD` line having been counted.
`XmlFmt` loads by C's rule: `UNKNOWN` alone is compared case-sensitively, `NATIVE`, `QUOTED` and `IVOA` match in any case, and any other text is AST__RDERR `Illegal value '<text>' supplied for the XmlChan component 'XmlFmt'.`, with the class of the reading Channel in the prefix.
The wrapped documents separate their Objects with comments, not text, since non-blank text outside every element is AST__XMLCM.
Two tests follow the C pin `bd21b6d2`: `xml_length_sixty_splits_the_deep_cmpmap_and_reads_back` ports `testxmllength`, and the `xml_round_trip_*` sweeps port the `roundtrip --via xml` family, run in seven settings of the writer.
End of input inside any open element, whether the element being returned, one being searched or one left open by an earlier read, is AST__XMLWF `End of XML input text reached whilst reading the content of element <tag>.` (`xml.c:6250`), not a silent `None`.
The reader keeps C's document state between reads, the root, the prologue's DOCTYPE and the epilogue, and ports `Multiple root elements encountered.` (`xml.c:7022`), the DOCTYPE-in-body and `Multiple DOCTYPE tags` errors (`xml.c:6985`, `:6991`) and the XML-declaration-in-body error (`xml.c:6723`), each probed against C.
Namespace URIs are kept as written, as C neither decodes nor escapes them; a prefix bound to `""` is a namespace; an element with an unbound prefix has no namespace, even after the AST default namespace is added.
The `within element` errors for text or an element inside an unwanted element at Skip 0 cannot be reached within one read, as the unwanted element is reported first.
They are reached across reads when Skip changes: a read with Skip set that returns an Object from inside a wrapper leaves the wrapper open, and a read with Skip clear then meets the wrapper's content.
The port carries C's five such errors, for character data (`xml.c:6314`), an element (`:7046`), a CDATA section (`:6920`), a processing instruction (`:6741`) and a comment (`:6881`), with a unit test in `tree.rs`.
An element nested more than `MAX_XML_NESTING` deep, `MAX_NATIVE_NESTING + 1` so that Objects nested to the Native limit read, counting the wrappers open around it, is AST__LDERR, a port-only limit tested in `test_nesting_limits.rs`.
Walking compound Mappings without recursion would let it be raised or removed; `PLAN.md` §6 records that as future work ("Future work: walk compound Mappings without recursion").
`XMLNS` has no `#[doc(alias = "AST__XMLNS")]`: the C documentation audit (`test_c_docs_audit.rs`) requires a ledger row for every alias, and `docs/audits/c-docs/ledger.tsv` and `c-headers.tsv` have no row for the macro.
The relaxation lists are named `XML_EXACT_EXCLUDED` and `XML_MESSAGE_EXCLUDED`, not `*_RELAXED`, as the repository's other lists are.
`XML_MESSAGE_EXCLUDED` has two rows, `unclosed-tag` and `unterminated-quote`; `mismatched-end` matches C, because the end-tag messages of `xml.c` (`:6789`, `:6795`) are ported.
`unterminated-quote.xml` does not in fact leave a quote open, C reporting it as an illegal XML tag; the row keeps its name.
An `_attribute` with no value that no loader asks for is a leftover in C and a conversion error in the port, which converts every element before the loaders run.
The `<bad>` reader test uses a hand-written KeyMap, since a C PointSet dump omits bad coordinates; `<bad>` appears in the corpus only in the `.full1.xml` files, as a default.
The `.full1.xml` files carry C's `RefCnt` and `Nobj` lines, live process counts the port never writes; the writing comparison drops exactly those two attribute names, and a companion test checks that every `full1` file holds them.
`bad-int.xml` gained `<_isa class="Mapping"/>`, so that `Nin` is read and fails as an integer.
`OpenElement` carries the element's attributes, beyond the spec's shape, for C's tag text in messages.
No C `Dump` writes a nested Object as unset, every `astWriteObject` passing `set` 1, so the test of an unset nested Object in "Tests and gates", item 1, has nothing to exercise, and the writer's `default="true"` branch for an element is kept for the rule's sake alone.
The C branch `u/timj/xml-corpus` merged upstream as Starlink/ast PR 130, at `bd21b6d2`, where the pin now is.
The corpus holds fifteen Objects and 120 setting files, `cmpmap-deep` added with the C fix to `OutputText`.
`OutputText`'s rules are C's own after `f5a2a1cb`, and the port no longer differs from them except at a multi-byte character.
The third of the four sequenced projects that close the text-channel gap, as listed in [`2026-12-02-stcschan-design.md`](2026-12-02-stcschan-design.md) ("Later projects"): StcsChan (done), the browser STC-S and MOC page (done as the egui demo), XmlChan in its NATIVE and QUOTED formats (this document), and the STC-X reader, XmlChan's IVOA format, which follows on its own pull request.
Branches: `u/timj/xmlchan` in this repository, and `u/timj/xml-corpus` in the C submodule for the corpus and its checker, which the user merges upstream later.
Related: the port design, [`2026-04-20-rust-port-design.md`](2026-04-20-rust-port-design.md) ("Channel / Plot split", "Serialisation"); the StcsChan design, whose Channel-subclass template and corpus pattern this follows; `crates/starlink-ast/src/channel/mocchan.rs` and `channel/stcschan/`, the two ported Channel subclasses; `PLAN.md` §6 (KeyMap or Node; relaxations).

## Intent

Port `xmlchan.c`'s NATIVE and QUOTED formats, so that any AST Object writes through an XmlChan as the XML the C library writes, byte for byte, and any XML the C library writes or accepts in those formats reads back to the Object it describes, with the C library's errors where `xmlchan.c` itself issues them.
The XML is parsed and written with the `quick-xml` crate rather than a port of C's own parser and formatter in `xml.c`.
XmlChan is one of the two Channel classes with no Rust counterpart.
Porting its AST dialect unblocks `testxmlchan.c`, the guide section "Storing AST Objects as XML (XmlChan)", the five ledger rows, and the element tree on which the STC-X reader of the next project is built.

## Goals

- `XmlChan`, a `Channel` with the attributes XmlFormat, XmlLength and XmlPrefix, the C library's defaults (Comment off, Full -1, Indent 0, XmlLength 0, no prefix), and C's writing rules: a write of any Object produces C's XML, in NATIVE or QUOTED form as XmlFormat selects, laid out as C lays it out for the Channel's Indent and Comment, filtered as C filters it for its Full, prefixed as XmlPrefix asks, and split into lines of at most XmlLength characters by C's rule.
- Reading: one Object per read, taken from the first element of the source from which an Object can be made, stopping at that element's end tag and leaving the rest of the text, and the enclosing elements still open, for the next read; C's Skip rule for anything before it; C's errors, with C's text, for every condition C detects on well-formed XML, whether `xmlchan.c` detects it (an element or text left over after loading, a value that is not a number, an attribute with no value, an `_isa` with no class) or `xml.c` does (non-blank text outside every element, text or a CDATA section where Skip forbids it); C's AST__XMLWF for XML that is not well formed, with the parser's own message.
- The XmlFormat default that follows the last document read, as C's does: NATIVE unless the document carried a `quoted` attribute (QUOTED) or an element in an IVOA namespace (IVOA).
- An XmlChan's own Native dump and load byte for byte with C (`XmlLen`, `XmlFmt`, `XmlPrf`).
- `testxmlchan.c` ported as a Rust test.
- A corpus of Objects and the XML C writes for each under a fixed set of attribute settings, with the Native dump each XML reads back to, and a corpus of documents C refuses, each with its error code and message, both in the shared fixture tree with a C checker that must pass on them ("Tests and gates").
  The port is held to the corpus by tests with no skip mode and an exact comparator; a case that cannot be compared exactly goes in a named relaxation list with a reason and a companion test, and `PLAN.md` §6 counts it.
- The documentation that goes with a ported class: module and item docs with `#[doc(alias)]` for every C name, the guide section "Storing AST Objects as XML (XmlChan)", the ledger rows flipped from `not-ported`, a `CHANGELOG.md` entry, and the `PLAN.md` rows.

## Non-goals

- The STC-X reader, XmlChan's IVOA format: the next project.
  The `XmlFormat::Ivoa` value exists, is settable, dumps and loads, and is detected as the default after reading an IVOA document, but no IVOA element can be read; such an element is treated as C treats an IVOA element it has no reader for ("Reading", step 3).
- Writing in the IVOA format: C has no IVOA writer, and a write with XmlFormat set to IVOA produces NATIVE output in C.
- A port of `xml.c`, or parity of error messages for XML that is not well formed ("Approaches considered").
- Attribute strings (`starlink_ast::attributes`) for the three attributes; the C-ABI shim's `astXmlChan` and `AST__XMLNS`.
  The layer covers FitsChan and no other Channel, so XmlChan joins MocChan and StcsChan in the `PLAN.md` §1 row.
- XML the C writer never produces: an XML declaration, a DOCTYPE, CDATA sections and processing instructions are accepted on read, where `quick-xml` parses them and C's rules decide what becomes of them, and never written.
- A streaming or SAX-style public API: `Channel::read` returns an `AnyObject`, as every Channel does.

## Anti-goals

- A comparator that normalizes whitespace, layout or escaping (the user's decision, "Approaches considered").
  The corpus is compared byte for byte; a case that differs gets a named, counted relaxation.
- A second data model.
  The Node tree is the model of an Object's description in this port, and NATIVE and QUOTED are a transliteration of the Native text, so this Channel is a second renderer and parser of `Node`.
  This settles the `PLAN.md` §6 question "KeyMap or Node" for XmlChan: Node.
- A tolerance, threshold or iteration count with no analogue in `xmlchan.c` (CLAUDE.md, stop signal 1).
- A skip mode in the corpus tests.
- `todo!()` or a panic on user input: an IVOA element and other unsupported input fail with an `AstError`, as C fails.

## Background

### The C class

`xmlchan.c` is 14,428 lines; `xml.c`, its XML parser and formatter, 7,119.
About 60% of `xmlchan.c` is the IVOA readers, out of scope here.
The class overrides the Channel protocol's writing methods `WriteBegin`, `WriteIsA`, `WriteString`, `WriteInt`, `WriteInt64`, `WriteDouble`, `WriteObject` and `WriteEnd`, its reading methods `Read`, `ReadClassData`, `ReadString`, `ReadInt`, `ReadInt64`, `ReadDouble` and `ReadObject`, the attribute defaults `GetComment`, `GetFull` and `GetIndent`, and `Dump`, and adds three attributes.
No generic driver calls back into XmlChan through its vtab, so there is no architecture seam to keep; the overrides are the Channel protocol itself, which the port replaces with the Node tree.

Attributes and defaults (`xmlchan.c:13202-13434`, `:14222-14240`):

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| XmlFormat | NATIVE, QUOTED or IVOA | the format default (`formatdef`), NATIVE until a read sees otherwise | QUOTED adds `quoted="true"` to every string value; IVOA selects the STC-X readers on read and is NATIVE on write |
| XmlLength | int | 0, meaning no limit; a negative value is stored as 0 | the longest line passed to the sink |
| XmlPrefix | string | `""` | the namespace prefix on every element written; empty means the top-level element declares `xmlns` instead |
| Comment | bool | 0 (`GetComment`, `:4817`); Channel's default is 1 | |
| Full | int | -1 (`GetFull`, `:4854`); Channel's default is 0 | |
| Indent | int | 0 (`GetIndent`, `:4891`); Channel's default is 3 | any non-zero value selects the indented layout; the value is not a width |

The format default is reset to NATIVE at the start of each read (`Read`, `:7007`), set to QUOTED by the first `_attribute` element carrying a `quoted` attribute (`ReadString`, `:7629`), set to IVOA by any element in an IVOA namespace (`IsUsable`, `:5209`), and restored to its previous value if the read fails.
Setting XmlFormat from a string accepts `native`, `quoted` and `ivoa` in any case and reports AST__BADAT for anything else (`SetAttrib`, `:9300`).

**Writing.**
A class's `Dump` calls the Channel protocol, and XmlChan's overrides build a tree of `xml.c` element structures, C's own small DOM, under `this->container`; the outermost `WriteEnd` (`:12386`) formats the tree to one string, splits it at every newline, and passes each piece through `OutputText` (`:6023`), which splits it again at XmlLength.
The tree is built as follows.

- `WriteBegin` (`:12115`): an element named after the class, with the XmlPrefix as its prefix.
  A top-level element declares the namespace `http://www.starlink.ac.uk/ast/xml/` (`AST__XMLNS`): as `xmlns="..."` when the prefix is empty, as `xmlns:<prefix>="..."` otherwise.
  A nested Object's element has `label="<item name>"`.
  An Object written as unset has `default="true"`.
  With Comment set, the class description (the `Begin` line's comment in Native text) becomes an XML comment as the element's first content item, and the usage comment of a nested Object (the item's comment) becomes a `desc` attribute of the element.
  The guide's example (`sun_master.tex:15289`) shows these two the other way round; the library does what this paragraph says, as the reference build confirms.
- `WriteString`, `WriteInt`, `WriteInt64`, `WriteDouble` (`:13045`, `:12622`, `:12769`, `:12228`): an `_attribute` element with `name`, then `quoted="true"` for a string in QUOTED format, then `value`, then `desc` with Comment set and a non-empty comment, then `default="true"` for an unset value, in that attribute order.
  Each is written only if `Use` (`:11780`) says so: a set value always, an unset one when it is helpful and Full is at least 0, or when Full is positive, which is Channel's rule.
  A double is `%.*g` with `AST__DBL_DIG` digits (17), or `<bad>` for AST__BAD; an integer is `%d`.
  Nothing inside an unset Object is written (`this->objectset` guards every item method, `:12333`, `:12622`, `:12769`, `:12872`, `:13007`, `:13145`).
- `WriteIsA` (`:12813`): an `_isa` element with `class` and, with Comment set, `desc`, written only when an item was written since the last `Begin` or `IsA`, or Full is positive, which is Channel's rule.
- `WriteObject` (`:12907`): if `Use` allows it, the nested Object is written through the Channel with the item name, set flag and comment recorded for its `WriteBegin`.
  An unset nested Object therefore writes as its element with `default="true"`, its `desc`, and its class comment, and nothing else.
  Channel's Native text writes an unset Object as its commented name alone, with no body.
- `WriteEnd`: when the element being closed is the top-level one, the tree is formatted: by `astXmlShow` if Indent is non-zero, else by `astXmlFormat` (`xml.c` `Format`, `:3924`, with `ind` 0 or -1).
  `Format` with no indentation writes the whole tree with no whitespace between items.
  With indentation, each content item goes on its own line indented three spaces (`IND_INC`, `xml.c:75`) more than its parent, and the closing tag on its own line at the parent's indentation.
  An opening tag (`FormatTag`, `:4164`) is the name, then `xmlns`, then namespace prefix declarations, then the attributes in insertion order, each `name="value"` separated by one space, then `/>` for an element with no content items or `>` otherwise.
  `AddEscapes` (`:405`) replaces `<`, `>`, `"`, `'` and `&` in attribute values and character data with the five named entities; the text of an XML comment is written as it is.
- `OutputText` (`:6023`): with XmlLength under 1 the line goes to the sink whole.
  Otherwise characters are counted, noting the last space and the last closing quote; when the count reaches `XmlLength - 2` the line is cut, inside a quote at the last closing quote, outside one at the later of the last space and the last closing quote, and at the current character if there is neither; the cut piece is written and counting restarts.
  So the one-line form at XmlLength 60 splits into lines beginning `>` or `/>` or ` name=...`, and the reader rejoins them.

**Reading.**
`Read` (`:7007`) calls `ReadXmlText` (`:7743`), which runs `xml.c`'s `astXmlReadDocument` (`:5896`) with `GetNextChar` (`:4931`) as the character source and `IsUsable` (`:5209`) as the interest callback, passing the Channel's Skip.

- `GetNextChar` takes lines from the Channel's source with `astGetNextText`, skipping empty ones, and returns their characters one by one with nothing between one line and the next; the unread remainder of a line is kept in a per-thread static buffer across reads, so a read that stops mid-line leaves the rest for the next read.
  `reset_source` makes the next read start on a fresh line after construction, copying or loading.
- `astXmlReadDocument` combines SAX and DOM: it parses from the source, asks `IsUsable` at each element start whether the element is wanted, builds the complete element tree of the first wanted element, and returns it, reading no further.
  The parse state lives on between reads in `this->readcontext` (`ReadXmlText`, `:7743`): the document, the element whose content was being read when the last read stopped, and the namespace declarations of every element still open.
  So a document that wraps several Objects in one element the reader does not want reads them one per call, each resolving the wrapper's namespace declarations, and a read that meets only the wrapper's end tag and the end of the source returns no Object and no error; two Objects at the top level work because `Remove` detaches the first from the document before the second is parsed (`xml.c:2740`).
  `Copy` (`xmlchan.c:13439`) sets the context to NULL, so a copy starts both on a fresh line and outside every element.
  An element that is not wanted is skipped with its content when Skip is set, or reported with AST__BADIN as `astRead(XmlChan): Cannot interpret the input data: "<tag>".` when Skip is zero (`xml.c:7043`).
  Within an unwanted element, non-blank character data is passed over when Skip is set and is AST__BADIN `astRead(XmlChan): Cannot interpret the input data "<text>" within element <parent tag>.` when it is not (`:6308`); a CDATA section outside every element is AST__BADIN `... : "<text>".` at Skip zero (`:6917`).
  Non-blank character data outside every element, before the first Object or after one, is handed to `astXmlAddCharData` for the document's prologue or epilogue, which refuses it whatever Skip is with AST__XMLCM, `astXmlAddCharData(xml): Illegal attempt to add non-white character data to the prologue or epilogue of an XML document: "<text>".` (`:6330`, `astXmlAddCharData_`); text at the very end of the source, with no tag after it, is never added and so never refused.
  A comment or processing instruction outside every element goes into the prologue or epilogue without error at any Skip, as does an XML declaration or a DOCTYPE.
  Markup it cannot parse is AST__XMLWF, `Illegal XML tag "<text>" encountered.` and some two hundred and ninety other messages across `xml.c`.
  `RemoveEscapes` (`:5493`) decodes exactly the five named entities; a numeric character reference is left as it is.
- `IsUsable` returns 1 for an element in an IVOA namespace (`FindIVOAClass`, `:4242`: a namespace URI containing both `STC` or `stc` and `IVOA` or `ivoa`, or one of the three `urn:nvo-` URIs) that has a reader, and sets the format default to IVOA for any IVOA element; for an element with no namespace or the AST namespace it returns 1 when `astGetLoader` knows the element's name, which is every AST class, Axis, SkyAxis and PointSet included; otherwise -1, so the element's content is searched for a usable element.
- `MakeAstFromXml` (`:5311`) branches on the effective XmlFormat, the set value or else the format default (`:5363`): in IVOA format the matching reader builds the Object, and an element with no reader, such as a NATIVE element read with XmlFormat set to IVOA, is AST__INTER `astRead(XmlChan): MakeAstFromIVOA does not support IVOA class "<name>" (internal AST programming error).`; otherwise the element becomes the current container and the class's loader is invoked, which reads through the protocol.
  `ReadClassData` (`:7097`) records the class whose loader is asking and labels every content element with the class it belongs to, the class of the next following `_isa` or the element's own class if there is none, which is Channel's values-list scoping.
  `FindAttribute` (`:4037`) finds an `_attribute` whose `name` matches case-insensitively, is not `default="true"`, and belongs to the asking class; `FindObject` (`:4448`) does the same for a non-`_attribute` element by `label`.
  `ReadString` returns the `value` attribute, or `astRead(XmlChan): No value for attribute "<name>" within element "<tag>".` if there is none; `ReadDouble` (`:7195`) accepts `<bad>` or what `%lf` reads completely, else `astRead(XmlChan): The value "<name> = <value>" cannot be read as a double precision floating point number.`; `ReadInt` likewise for `%d`.
  `FindNextIsA` (`:4367`) reports `astRead(XmlChan): The tag <tag> does not include a "class" attribute.` for an `_isa` without one.
  Each value read is removed from the tree by `Remove` (`:8859`), and when an Object's element is finished, `Remove` reports what is left: an element that is not `_isa` and not `default="true"` as AST__BADIN `astRead(XmlChan): The following tag was not recognised as valid input within a <class>: <tag>`, non-blank character data as `... The following character data was not recognised as valid input within a <class>: <text>`, a CDATA section and a processing instruction with their own wording.
  These are errors whatever Strict and ReportLevel say; the Channel's warning mechanism (`Report`, `:8976`) serves only the IVOA readers.
  A nested Object's leftovers are reported when it is read, before its parent's.
- `Dump` (`:13544`) writes `XmlLen` (set flag, not helpful, comment "XML buffer length"), `XmlFmt` (set flag, helpful, the format name or `UNKNOWN`, "Formatting system") and `XmlPrf` (set flag, helpful, "Namespace prefix"); the loader (`:14360`) reads them back, an `UNKNOWN` format leaving XmlFormat unset.
- `Copy` (`:13439`) copies the prefix and resets the read context, so a copy starts reading on a fresh line.

The reference build shows the result for the FrameSet `testxmlchan.c` builds, at the defaults on one line:

```xml
<FrameSet xmlns="http://www.starlink.ac.uk/ast/xml/"><_attribute name="Nframe" value="2"/><_attribute name="Currnt" value="2"/><_attribute name="Lnk2" value="1"/><Frame label="Frm1"><_attribute name="Title" value="A new title"/><_attribute name="Naxes" value="2"/><Axis label="Ax1"/><Axis label="Ax2"/></Frame><SkyFrame label="Frm2"><_attribute name="Naxes" value="2"/><SkyAxis label="Ax1"/><SkyAxis label="Ax2"/><_isa class="Frame"/></SkyFrame><UnitMap label="Map2"><_attribute name="Nin" value="2"/><_isa class="Mapping"/></UnitMap></FrameSet>
```

and with `indent=1,comment=1` in QUOTED format:

```xml
<FrameSet xmlns="http://www.starlink.ac.uk/ast/xml/">
   <!--Set of inter-related coordinate systems-->
   <_attribute name="Nframe" value="2" desc="Number of Frames in FrameSet"/>
   <_attribute name="Currnt" value="2" desc="Index of current Frame"/>
   <_attribute name="Lnk2" value="1" desc="Node 2 is derived from node 1"/>
   <Frame label="Frm1" desc="Frame number 1">
      <!--Coordinate system description-->
      <_attribute name="Title" quoted="true" value="A new title" desc="Title of coordinate system"/>
      <_attribute name="Naxes" value="2" desc="Number of coordinate axes"/>
      <Axis label="Ax1" desc="Axis number 1">
         <!--Coordinate axis-->
      </Axis>
      <Axis label="Ax2" desc="Axis number 2">
         <!--Coordinate axis-->
      </Axis>
   </Frame>
   <SkyFrame label="Frm2" desc="Frame number 2">
      <!--Description of celestial coordinate system-->
      <_attribute name="Naxes" value="2" desc="Number of coordinate axes"/>
      <SkyAxis label="Ax1" desc="Axis number 1">
         <!--Celestial coordinate axis-->
      </SkyAxis>
      <SkyAxis label="Ax2" desc="Axis number 2">
         <!--Celestial coordinate axis-->
      </SkyAxis>
      <_isa class="Frame" desc="Coordinate system description"/>
   </SkyFrame>
   <UnitMap label="Map2" desc="Mapping between nodes 1 and 2">
      <!--Unit (null) Mapping-->
      <_attribute name="Nin" value="2" desc="Number of input coordinates"/>
      <_isa class="Mapping" desc="Mapping between coordinate systems"/>
   </UnitMap>
</FrameSet>
```

### What exists in the Rust port

- `Channel` (trait), `ChannelBase` (source and sink, line reading with lines handed back, SourceFile and SinkFile, warnings, the IntraMap registry, dump and load of the Channel parts), `ChannelConfig` with the per-class defaults `default_skip`, `default_full` and `default_indent` (no `default_comment` yet), and `MocChan` and `StcsChan` as templates for constructors, attributes, `Channel` and `Serializable`.
- The Node tree (`serial/node.rs`): `Node` with its class, class comment and ordered items; `NodeItem` with key, `NodeValue` (`Int`, `Double`, `String`, `Object`, `Unset`), the `text` a value was read from, its comment, its `helpful` flag and a `ReadFlag` set when a loader reads it; `IsA` items; `Node::section` scoping lookups by class as C's values lists do; `get_int`, `get_double` and `get_string` decoding `text` as C's `astRead<Type>` functions do, `<bad>` included.
- `any_object_to_node` and `any_object_from_node` for every class, `is_no_loader_error` for a class the port cannot load on its own, and `with_registry` for IntraMaps.
- `NativeChannel` as a renderer (`native_write.rs`: `RenderOptions`, the Use rule, the IsA rule, `format_double_g` with `DBL_DIG` 17) and a parser (`native_stream.rs`, `native_read.rs`: `parse_scalar_value` classifying a token as `Int`, `Double` or `String`) of Node.
- `ErrorCode` variants for the five XML codes of `ast_err.msg` (`XMLNM`, `XMLCM`, `XMLPT`, `XMLIT`, `XMLWF`) and `Badin`, `Badat`.
- `quick-xml` 0.41 in `Cargo.lock` through the demo's `winit`: MIT, pure Rust, no required dependencies, MSRV 1.79 against the workspace's 1.87, a pull parser over `BufRead` that consumes only the bytes of each event it returns (`reader/buffered_reader.rs`, `read_with`), a namespace-resolving `NsReader`, a `Writer` with optional indentation whose attribute values are escaped with the same five entities C uses, and `escape`/`unescape` helpers.
- No fixture for the AST XML dialect exists upstream or here; `testxmlchan.c` builds its Object in memory.
  The ten STC-X documents `teststc_eg1` to `eg10` are mirrored for the next project.
- The ledger has the five XmlChan rows (`class`, `XmlFormat`, `XmlLength`, `XmlPrefix`, `function astXmlChan`) as `not-ported`; the guide README has sections 15289 and 15402 as "dropped: XmlChan is not ported", and `test_guide.rs` forbids the words `XmlChan` and `XmlChans` in guide prose.

### The C test

`testxmlchan.c` (154 lines) builds a FrameSet of a 2-D Frame with Title "A new title" and a SkyFrame joined by a UnitMap, writes it through a basic Channel, then for each of NATIVE and QUOTED writes it through an XmlChan with `indent=1,comment=1` and XmlLength 500, reads the XML back through a second XmlChan, writes the result through a basic Channel, and requires the two Channel texts to be equal line for line.
It has no fixture files.

## Approaches considered

**The parser.**

1. `quick-xml`'s pull parser fed from the Channel source, building a small element tree of our own for the one element being read. Chosen.
   It reads one element at a time out of a stream that may hold several Objects and text before or after them, which is C's model; the tree is the subset of C's `AstXmlElement` the readers walk (name, namespace, attributes in order, content items), about 150 lines, and the next project's readers walk the same tree.
2. `roxmltree`, a complete DOM. Rejected: it needs one complete, well-formed document, so a stream of several top-level Objects, or trailing text, cannot be read as C reads it, and the Skip rule has nothing to apply to.
3. A port of `xml.c`. Rejected by the user: 7,000 lines whose only gain over a standard parser is C's own messages for XML that is not well formed.
4. `xml-rs`, also in the lock file. Rejected: an older and slower event parser with no advantage over `quick-xml`.

**The writer.**

1. Node rendered through `quick-xml`'s `Writer`, then C's `OutputText` splitting. Chosen by the user (standard tooling for output as for input).
   The writer with no indentation gives C's one-line form, with three-space indentation gives C's indented form, and escapes attribute values with the same five entities, so the bytes are expected to match; `quick-xml` is a dependency for reading in any case, so escaping is symmetric.
2. A hand-rolled renderer of about the same size, byte-exact by construction. Not chosen; kept as the fallback if the `Writer` cannot be made to produce C's layout in some case.

**The corpus gate.**

1. Exact bytes by default, with a named per-case relaxation to canonical comparison if a case ever differs, counted in `PLAN.md` §6 with a companion test that fails when the case starts matching. Chosen by the user on Claude's recommendation.
   It keeps the repository's rule that a comparator normalizes nothing it has no fixture for (CLAUDE.md, "Comparators and skip modes"), and catches a wrong indent or a stray space; given the layouts above, no relaxation is expected.
2. Canonical comparison of every case (both texts parsed, event streams compared with whitespace-only text dropped) with a separate exact check of each case's line count and longest line. Not chosen: indentation and line breaks would be invisible to the gate except through those two numbers.

## Design

### Module and types

`crates/starlink-ast/src/channel/xmlchan/`:

- `mod.rs`: `XmlChan`, its constructors (`new`, `from_string`, `with_string_sink`, `from_file`, `to_file`, as `NativeChannel` has), source and sink setters, SourceFile and SinkFile, the three attributes, `impl Channel`, `impl Serializable`, and the `XmlFormat` enum.
- `tree.rs`: the element tree (`XmlElement` with name, resolved namespace, prefix, attributes in order, and content items: element, character data, comment, CDATA, processing instruction), the source adapter, and the reader that returns the first usable element.
- `read.rs`: element tree to Node, and the leftover report.
- `write.rs`: Node to XML text, and `OutputText`.

```rust
pub enum XmlFormat { Native, Quoted, Ivoa }
pub struct XmlChan { base: ChannelBase, xml_format: Option<XmlFormat>, format_default: XmlFormat, xml_length: Option<i32>, xml_prefix: Option<String>, pending: XmlSourceState }
pub const XMLNS: &str = "http://www.starlink.ac.uk/ast/xml/";
```

`XmlChan` is re-exported from `channel` and `lib.rs` as `MocChan` and `StcsChan` are, and `AnyObject` gains `XmlChan(Box<XmlChan>)` with its `from_node` and `to_node` dispatch.
`quick-xml` becomes a workspace dependency of `starlink-ast` with no features, not optional: the two ported Channels are not optional either, a feature would make the `AnyObject` variant conditional in every match, and the crate compiles for `wasm32-unknown-unknown` as the plotter needs.

### Attributes

| Rust | C | Notes |
|---|---|---|
| `xml_format() -> XmlFormat`, `set_xml_format(XmlFormat)`, `test_xml_format`, `clear_xml_format` | XmlFormat | unset gives `format_default`, which every read updates; the string forms `native`, `quoted`, `ivoa` belong to the attribute-strings layer, a non-goal |
| `xml_length() -> i32`, `set_xml_length(i32)`, `test_`, `clear_` | XmlLength | a negative value is stored as 0; default 0 |
| `xml_prefix() -> &str`, `set_xml_prefix(&str)`, `test_`, `clear_` | XmlPrefix | default `""` |

`ChannelConfig` gains `default_comment: bool` beside `default_skip`, `default_full` and `default_indent`, and `ChannelConfig::xmlchan()` sets Comment false, Full -1, Indent 0.
`ChannelConfig::comment()` returns `default_comment` when unset.

### Writing

`Channel::write(obj)`:

1. `any_object_to_node(obj)`.
2. Render the Node with a `quick-xml` `Writer` over a `Vec<u8>`: `Writer::new` when `config.indent()` is 0, `Writer::new_with_indent(_, b' ', 3)` otherwise (C's Indent is a switch, not a width).
   For each Node, a `Start` or `Empty` event named `class` with the prefix, carrying `xmlns` or `xmlns:<prefix>` on the top-level element, `label` for a nested Object, `default="true"` for an unset one, and `desc` for its item comment when Comment is set.
   With Comment set and a class comment present, a `Comment` event as the first content item.
   For a set Node, its items in order: an `_attribute` `Empty` event for a scalar value that `Use` admits, with `name`, `quoted="true"` for a `String` in QUOTED format, `value` (ints as decimal, doubles through `format_double_g(v, DBL_DIG)`, `BAD_VALUE` as `<bad>`, strings as they are), `desc` when Comment is set and the comment is non-empty, `default="true"` for an `Unset`; an `_isa` `Empty` event for an IsA item when an item has been written since the last Begin or IsA or Full is positive, with `class` and `desc`; a nested element for an Object item that `Use` admits.
   For an unset Node (an Object item wrapped in `Unset`), nothing inside but the class comment.
   An element with no content items is written as `<x/>`.
   The Use rule and the IsA rule are the native renderer's; the builder factors them out of `native_write.rs` or copies them with the C citations.
3. Split the rendered text at newlines and pass each line through `output_text`, a port of `OutputText` with its exact cut rule, which passes the pieces to `ChannelBase::write_line`.
4. Return 1.

The rendered text must be checked against C's attribute order and escaping in the corpus; the `Writer`'s attribute values are escaped by its `Attribute::from((&str, &str))` with `escape`, the five entities.
If the `Writer` cannot reproduce C's bytes in some case, the fallback is to write that construct by hand into the same buffer, not to relax the gate.

A clone shares the source and sink, as every Channel does, keeps the three attributes and the format default, and starts reading on a fresh line, as C's copy does.

### Reading

`Channel::read()`:

1. **The source adapter and the read context.**
   A `BufRead` over `ChannelBase::read_line`: `fill_buf` returns the unread remainder of the current line, or the next non-empty line, with nothing between one line and the next, as `GetNextChar` does; `consume` advances within it.
   The read context, `pending`, lives on between reads as C's `readcontext` does, and holds the unread remainder of the line at which the last read stopped and the stack of elements still open at that point, each with its name, prefix and namespace declarations.
   A fresh `quick-xml` `Reader` is made for each read over the adapter, with text untrimmed, empty elements not expanded and unmatched end tags allowed, since the end tag of an element opened in an earlier read is matched against the port's own stack, not the parser's; namespaces are resolved by the port's own scope stack, which spans reads, rather than by `NsReader`, whose scope cannot.
   An end tag that matches the top of the stack pops it and reading goes on with the parent's content; one that matches nothing is AST__XMLWF with C's mismatched-tag wording where the message is C's and the parser's otherwise.
   C keeps the line remainder in a per-thread static shared by every XmlChan, so two XmlChans read alternately in one thread would mix their text; the port keeps one per XmlChan, a divergence recorded in `docs/issues/c-library-quirks.md`.
   A clone, and an XmlChan loaded from a dump, start with an empty context, on a fresh line and outside every element, as C's copy and loader do.
   SourceFile and the IntraMap registry work as for every Channel.
2. **The reader.**
   Events are read until a usable element has been read in full or the source ends.
   Outside every element: a declaration, DOCTYPE, comment or processing instruction is passed over at any Skip; whitespace is passed over; a CDATA section is AST__BADIN `Cannot interpret the input data: "<text>".` at Skip zero and passed over otherwise; other character data is AST__XMLCM with `astXmlAddCharData`'s message at any Skip, unless the source ends after it, when it is dropped.
   At an element start: usable when its namespace is none or `XMLNS` and its name is one `astGetLoader` knows (a function `serial::has_loader(name)` added beside `any_object_from_node`, true for every class the C library has a loader for, Axis, SkyAxis and PointSet included), or when its namespace is an IVOA one and a reader for it exists (none in this project); an IVOA element sets `format_default` to IVOA whether or not it is usable.
   A usable element is read to its end tag into the element tree, and reading stops.
   An unusable element is searched: its content is read and each child element asked in turn (C's -1 answer), its non-blank character data passed over when Skip is set and AST__BADIN `... within element <tag>.` when it is not; when nothing usable is found inside it and Skip is set, reading goes on after its end tag; with Skip zero the first unusable element is AST__BADIN `Cannot interpret the input data: "<tag>".`.
   A `quick-xml` error is AST__XMLWF, `astRead(XmlChan): ` followed by the error's own text.
   End of source with no usable element gives `Ok(None)`, with no error even when the stack is not empty, as C gives.
3. **Element tree to Node.**
   An element whose name is a class becomes a `Node` of that class.
   Its items in order: an `_attribute` becomes a `NodeItem` keyed by its `name`, with `text` the `value`, `value` a `String` when `quoted="true"` is present and otherwise what `parse_scalar_value` makes of the text (as the Native reader classifies an unquoted token), comment the `desc`, and wrapped in `Unset` when `default="true"`; the first `quoted` attribute seen sets `format_default` to QUOTED when it is NATIVE.
   An `_isa` becomes an IsA item with its `class`, or the error `does not include a "class" attribute`.
   Any other element becomes an Object item keyed by its `label` (an empty key when there is none, which no loader asks for), wrapped in `Unset` when `default="true"`, converted recursively.
   A comment is dropped; non-blank character data, CDATA and processing instructions are kept beside the Node for the leftover report.
   An `_attribute` without `value` is the `No value for attribute` error at conversion.
   Scoping by `_isa` comes free: the loaders read through `Node::section`, which is what C's `definedby` labels implement.
4. **Load.** The effective XmlFormat, the set value or else `format_default`, decides the path as C's `MakeAstFromXml` does: IVOA with no reader for the element is AST__INTER with C's `MakeAstFromIVOA does not support IVOA class` message, reachable by setting XmlFormat to IVOA and reading a NATIVE document, and recorded in `docs/issues/c-library-quirks.md` as a user error C reports as an internal one; otherwise `any_object_from_node(&node)` within `with_registry`, as `read_native` does.
   No `Error while reading a <class> from a XmlChan.` context is added: that line is Channel's own `Read`, which XmlChan overrides, so a C XmlChan never produces it.
   A top-level element of a class the port has no `AnyObject` for, Axis, SkyAxis or PointSet, is read in full as C reads it and then refused as the Native reader refuses it (`PLAN.md` §1, "A PointSet dump does not load as an object").
   A value that cannot be decoded is reported through the Node's `record_read_error` as it is for the Native reader; the builder checks that its text is C's `cannot be read as a double precision floating point number` message with `<name> = <value>` and adjusts the Node's message for a Channel of class XmlChan if it is not.
5. **The leftover report.**
   The element tree and the Node are walked together, nested Objects first as C's `Remove` order has it: an item whose `ReadFlag` is unset, that is not `Unset` and not IsA, is AST__BADIN `The following tag was not recognised as valid input within a <class>: <tag>`, where the tag is reconstructed as C's `GetTag` formats it (name, attributes in insertion order with C's escaping, `/>` or `>`); non-blank character data, CDATA and processing instructions have C's three messages.
   The first such item ends the read with the error.
6. On error, `format_default` is restored to its value before the read.
   `warning_texts()` is empty after a NATIVE or QUOTED read; the IVOA readers' warnings belong to the next project.

### Native dump and load

`to_node`: the Object and Channel parts through `ChannelBase::write_parts`, then `XmlLen` (`write_int`, set flag, not helpful, "XML buffer length"), `XmlFmt` (`write_string`, set flag, helpful, `NATIVE`, `QUOTED`, `IVOA` or `UNKNOWN`, "Formatting system"), `XmlPrf` (`write_string`, set flag, helpful, "Namespace prefix").
`from_node`: `ChannelBase::read_parts` with the XmlChan config, then `xmllen`, `xmlprf` and `xmlfmt`, an `UNKNOWN` or absent format leaving the attribute unset, and `format_default` NATIVE.

### Tests and gates

1. **`test_xmlchan.rs`** in `tests/serial/main.rs`: the port of `testxmlchan.c`; the attribute defaults and their dump; the format default after reading NATIVE, QUOTED and an IVOA document; Skip zero and set with a foreign element before the Object; two Objects in one source read in turn, the second starting mid-line; Objects inside a foreign wrapper read one per call with the wrapper's prefix resolved, and the read after the last returning nothing; a clone of an XmlChan stopped inside a wrapper starting outside it; XmlLength splitting rejoining on read; XmlPrefix round trip; an unset nested Object (a Region's uncertainty at Full 0); the leftover errors; `<bad>`; a string with `<`, `>`, `"`, `'` and `&`.
2. **The corpus**, `crates/starlink-ast/tests/fixtures/xml/`, mirrored byte for byte from `ast_tester/fixtures/xml/` on the C branch `u/timj/xml-corpus`, as the STC-S corpus is, with a `README.md` of the same form:
   - `corpus.txt`: one row per Object, `<name>` and a comment.
   - `<name>.native`: the Object as a Native dump written by the C library, which the checker and the Rust test read through a Channel to get the Object.
   - For each of the settings `plain` (defaults), `indent` (Indent 1, Comment 1), `quoted` (QUOTED, Indent 1, Comment 1), `full0` (Indent 1, Comment 1, Full 0), `full1` (Indent 1, Comment 1, Full 1), `len60` (XmlLength 60), `len60-indent` (Indent 1, XmlLength 60), `prefix` (XmlPrefix `ast`, Indent 1): `<name>.<setting>.xml`, the lines the sink receives, each followed by a newline.
   - `<name>.<setting>.native`: the Native dump of what `<name>.<setting>.xml` reads back to, which must equal `<name>.native` for every setting (`full1` includes unset values the reader ignores).
   - The Objects, about a dozen: the `testxmlchan.c` FrameSet; a Frame with Title `Flux < 1 & "Q" > 'U'`; a ZoomMap; an Interval with one unbounded limit, for `<bad>`; a KeyMap with string, integer, double and vector entries and a nested Object; a CmpMap of three Mappings; a SkyFrame with several set attributes; a SpecFrame; a TimeFrame; a Circle with an uncertainty; a Polygon; a StcsChan, as a Channel saved through another.
   - `rejected/<name>.xml` and `rejected/<name>.error`: documents the C library refuses, the error file holding the status name on its first line and the message on its second, as the STC-S corpus's `.error` files do: an unknown element inside a Frame; an `_attribute` without `value`; an unreadable double; an unreadable integer; an `_isa` without `class`; a foreign first element at Skip 0; an IVOA element at Skip 0; text before the element, at Skip 0 and at Skip 1 (both AST__XMLCM); text inside a foreign wrapper element at Skip 0; a CDATA section before the element at Skip 0; non-blank text inside a Frame; a CDATA section inside a Frame; a processing instruction inside a Frame; a NATIVE document read with XmlFormat set to IVOA; a top-level Axis; an unclosed tag; a mismatched end tag; an attribute value with an unterminated quote.
     Each row says which Skip and XmlFormat the document is read with.
   - `wrapped/<name>.xml` with `wrapped/<name>.N.native`: documents with several Objects, one at the top level after another with text and comments between, and several inside one foreign wrapper element that declares the AST namespace on a prefix, read in turn from one XmlChan until it returns nothing; the dump of the Nth Object read must be the Nth `.native`, and the read after the last must give no Object and no error.
   - `ast_tester/check_xml_corpus.c`, modeled on `check_stcs_corpus.c` with a `--write` mode and one ctest per row, writes and checks every file above against the C library, comparing numeric tokens by `astEQUAL` through `compare_dumps.c` as the STC-S checker does; `crates/starlink-ast/tests/test_xmlchan_corpus.rs` checks the port, comparing every `.xml` and `.native` with the STC-S corpus's rule (`tests/common/stcs_corpus.rs`, `corpus_text_eq`): byte for byte on the capture platform, Linux x86_64, and elsewhere byte for byte in everything but numeric tokens, which must agree within libm's rounding, since a SkyFrame's or a Region's dump carries values that pass through libm and differ in the last digit between platforms, and CI runs on both Linux and macOS.
     The capture is made here, on Linux x86_64, with the reference build; the `.error` files are compared by code and message everywhere.
   - `XML_EXACT_RELAXED` (expected empty): cases compared canonically instead, each with a reason, and `relaxed_cases_still_differ` failing when one matches exactly.
     `XML_MESSAGE_RELAXED`: rejected cases whose message is `quick-xml`'s rather than C's, compared by code alone, each named with C's message in the comment, and `relaxed_messages_still_differ`.
     Messages C issues on well-formed XML, from `xmlchan.c` or from `xml.c`, are never relaxed: the port reproduces each.
     Both lists counted in `PLAN.md` §6 and listed in `test_verification_ledger.rs`.
   - `tests/fixtures/DIST_MANIFEST` and the `include` list of `Cargo.toml` gain `xml/`.
   - The pin of `reference/starlink-ast` moves to the head of `u/timj/xml-corpus`, so the `fixture-mirror` job sees both trees; the branch is fetched and based on `origin/master` before the first commit, and the user pushes it.
3. **The guide gate**: section 15289 ported, the `XmlChan` words allowed, 15402 still dropped with a reason naming the STC-X reader.
4. **The documentation gates**: `test_c_docs_audit.rs` on the five ledger rows and the aliases; `test_source_headers`; `test_area_membership`.
5. **Hardening**: `testcorruptinput.c`'s XmlChan cases are all STC-X and wait for the next project; the `rejected/` corpus is this project's hardening.

### Documentation

- Module docs for `channel::xmlchan` describing the two formats with the examples above, the defaults, the one-line and indented layouts, XmlLength, the read model (one element per read, Skip, the leftover errors), and a module-level note naming the C algorithm not ported, the IVOA readers (`xmlchan.c:490-2160` and `:2503-4030`), with what exposes it (`teststc.c`).
- `#[doc(alias)]`: `XmlChan`, `astXmlChan`, `XmlFormat`, `XmlLength`, `XmlPrefix`, `AST__XMLNS`.
- The ledger's five rows to `ported`.
- The guide: section 15289 "Storing AST Objects as XML (XmlChan)" ported into `guide/channels.md` from `sun_master.tex:15289-15400`, with the Frame example regenerated from the port so that the comment placement is the library's, and a doctest writing and reading a Frame; the README row to `guide::channels#...`; row 15402 to "dropped: the STC-X reader of XmlChan is not ported"; `test_guide.rs` `UNPORTED` loses `XmlChan` and `XmlChans`; `2026-10-23-user-guide-design.md` amended.
- `CHANGELOG.md` under Unreleased, Added: `XmlChan`, and the XML corpus.
- `PLAN.md`: §6 KeyMap-or-Node row records Node for XmlChan; §6 relaxation rows for the two lists; §1 attribute-strings row gains XmlChan; the tracker row for `testxmlchan.c` ported, `teststc.c` still deferred naming the next project; §8 the pending upstream merge of `u/timj/xml-corpus`.
- `docs/issues/c-library-quirks.md`: the per-thread read buffer; Indent as a switch; the guide's reversed comments, for an upstream documentation fix; the AST__INTER "internal AST programming error" a NATIVE document gets when XmlFormat is set to IVOA, which the user judges a C bug (a format mismatch is a user error and should be reported as one), for an upstream fix.
- The memory note on dropped guide rows is updated when the section lands.

## Stages

One pull request, `u/timj/xmlchan`, with commits in this order so that each stage is reviewable on its own:

0. The C corpus: `check_xml_corpus.c`, `fixtures/xml/` written by it, the CMake rows and a news fragment on `u/timj/xml-corpus` in the submodule; the pin moved; the corpus mirrored and `DIST_MANIFEST` updated.
1. `quick-xml` added; the element tree, source adapter and reader; `XmlChan` with its attributes, `Channel::read`, `Serializable`; `AnyObject::XmlChan`; the corpus read-back and rejected tests.
2. `Channel::write` and `output_text`; the corpus XML tests; the port of `testxmlchan.c`.
3. Documentation: module docs, aliases, ledger, guide, CHANGELOG, PLAN, quirks.

## Decided by the user

- XmlChan is two projects: the NATIVE and QUOTED formats now, the STC-X reader on a new pull request after it (2026-12-09).
- A standard crate parses and writes the XML; `xml.c` is not ported (2026-12-09, and recorded in the StcsChan design on 2026-12-02).
- The corpus gate compares exact bytes, with named per-case relaxations as the fallback (2026-12-09).
- The corpus and its checker go on a new branch of the C submodule, which the user merges upstream later (2026-12-09).

## Calls made by Claude, not yet reviewed by the user

- `quick-xml` as the crate, for the reasons in "Approaches considered", as a non-optional dependency.
- An element tree of our own built from `quick-xml` events, rather than a DOM crate.
- Node as XmlChan's data model, closing the `PLAN.md` §6 question for this class.
- The corpus's contents: a dozen Objects supplied as Native dumps, eight settings, and fourteen rejected documents.
- A per-XmlChan read buffer where C's is per thread, recorded as a quirk.
- The read context persists between reads as C's does, as the port's own element stack with namespace bindings over a fresh `quick-xml` `Reader` per read, rather than each read being a fresh stream (which would refuse a wrapper's end tag and lose its namespace scope).
- An IVOA element in this project behaves as an IVOA element C has no reader for: skipped with Skip set, an error without, and the format default set to IVOA.
- The effective XmlFormat gates the load path as C's `MakeAstFromXml` does, so XmlFormat set to IVOA refuses a NATIVE document with C's message.
- Every error C issues on well-formed XML is reproduced with C's code and text, those from `xml.c` included; only the messages for XML that is not well formed are `quick-xml`'s, as AST__XMLWF, relaxed by name in the rejected corpus.
- The corpus is captured on Linux x86_64 and compared by the STC-S corpus's rule: exact there, and exact but for the last digit of libm-derived numbers elsewhere.
  The alternative, limiting the Objects to values that never pass through libm, would leave the Frame and Region classes out of the corpus.
- `has_loader(name)` is true for every class C has a loader for, Axis, SkyAxis and PointSet included, so a top-level element of one of those is read as C reads it and refused as the Native reader refuses it.
- The tests live in the `serial` test program.
- One pull request with staged commits rather than one branch per stage.

## Left to the builder

- The shape of the `BufRead` adapter and of `pending` (the line remainder and the element stack), and how it survives between reads and is dropped by a clone.
- Whether `quick-xml`'s `Reader` or the port's own scan tells the end tag of a wrapper opened in an earlier read apart from a stray one, given `allow_unmatched_ends`.
- Whether the Use and IsA rules are factored out of `native_write.rs` or copied with their citations.
- How the element tree and the Node are walked together for the leftover report, and how `GetTag`'s text is reconstructed.
- The exact `quick-xml` calls, and whether the `Writer`'s indentation reproduces C's bytes in every corpus case or some construct is written by hand.
- The order of corpus rows and the exact attribute values of each Object.
- How the Node's value-decoding messages are phrased for an XmlChan where they differ from the Native reader's.

## The next project: the STC-X reader

- XmlChan's IVOA format: about 35 `*Reader` functions in `xmlchan.c`, building `Stc*` Regions, SkyFrames, TimeFrames, SpecFrames and the AstroCoords KeyMaps from STC-X elements, with `Report`'s warnings under Strict and ReportLevel; pure domain logic on the element tree this project builds.
- `FindIVOAClass`'s namespace test and `IsUsable`'s IVOA branch gain readers; `MakeAstFromXml`'s IVOA branch empties the element so the leftover report passes.
- Gates: `teststc.c` with its ten mirrored documents; `testcorruptinput.c`'s STC-X cases in the hardening tests; the guide's section 15402.
