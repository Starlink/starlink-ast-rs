# JavaScript API Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Publish the npm package `starlink-ast`: an ES module with TypeScript definitions over the WebAssembly build of the Rust port, with the surface of the design's section 8.

**Architecture:** Four stages, each its own branch and pull request, each leaving the tree green.
Stage 1 adds to `starlink-ast` what the binding needs (class names and hierarchy, `has_attribute`, attributes by name on a standalone Mapping).
Stage 2 settles the NaN-as-bad transform protocol.
Stage 3 is the binding crate's plain-Rust layer, tested natively.
Stage 4 is the wasm-bindgen wrappers, the thin TypeScript layer, the build script, the Node tests, CI and the release job.

**Tech Stack:** Rust 2024, `wasm-bindgen` 0.2.130 and `js-sys` 0.3.107 (both pinned exactly), `wasm32-unknown-unknown`, TypeScript 6.0 minimum, Node 24 and 26 with `node --test`, `wasm-opt`.

**Spec:** `docs/superpowers/specs/2026-12-08-javascript-api-design.md` (section numbers below are its).

## Global Constraints

- One branch per stage, each cut from `main` after the previous stage's pull request merges: `u/timj/js-api-1-library`, `u/timj/js-api-2-nan`, `u/timj/js-api-3-binding`, `u/timj/js-api-4-package`. Fetch and check against `origin/main` before the first commit. Never push.
- Library changes go in `starlink-ast` with tests, a `CHANGELOG.md` entry under `Unreleased`, a `#[doc(alias)]` and a ledger row (`docs/audits/c-docs/ledger.tsv`) for each item mapped from a C function; the binding converts types and marshals and holds no library logic.
- No heuristics, tolerances or mended inputs in the binding. No global tolerance in any comparator; each relaxation is per case, named in source, and counted in `PLAN.md` §6.
- No `Mutex`, allocation or extra work in any Frame attribute setter. No change to the Rust public API's shape for the binding's convenience.
- `wasm-bindgen = "=0.2.130"` and `js-sys = "=0.3.107"` in `[workspace.dependencies]`; both build scripts check the CLI against the pin.
- Names are the C functions' without `ast`, first letter lowered, acronyms as C spells them (`purgeWCS`, `findFits`). Axis numbers and frame indices are 1-based.
- Bad values are `NaN` in both directions; `BAD_VALUE` never reaches JavaScript. A failure throws `AstError`; binding-detected misuse throws `RangeError` or `TypeError`.
- Every object argument is taken by reference and copied; none is a by-value wasm-bindgen parameter.
- `unsafe` appears once (`unsafe impl Send` for the JavaScript table source, wasm32 only) with a justifying comment.
- Every owned source file (`.rs`, `.sh`, `.ts`, `.mjs`) opens with the two-line AURA copyright and SPDX header; extend `test_source_headers` to `.ts` and `.mjs` in Task 12.
- Comments describe the code as it is. Markdown has one sentence per line, American spelling.
- `cargo fmt`, the conda `cargo-clippy` binary with `--workspace --all-targets -- -D warnings`, and `cargo test -p starlink-ast --test meta` pass before each commit.
- **This host has no `rustup`, `node`, `wasm-bindgen` or `wasm-opt`.** Stages 1 to 3 run here in full. Stage 4's wasm32 build and Node tests run on a machine with those tools (the user's Mac) and in CI; a step marked **[wasm host]** cannot be verified here and must not be reported as verified from here.
- Test sketches name library constructors as shorthand (`ZoomMap::new(2, 2.5)`, `SkyFrameBuilder::new()`); use each class's actual constructor. The assertions and the binding's own signatures are exact.
- Floating-point probe captures (`*_oracle/cases.rs`) are never rewritten on Linux. The new probe of Task 5 holds text only, with values exactly representable in binary, so it is captured here.

## Decisions the spec left to the builder

| Question | Decision |
|---|---|
| Names | Crate `ast-js` (lib `ast_js`), package directory `js/`, script `tools/build_js.sh`. |
| Class name of a bare object | A public module `starlink_ast::classes` of free functions, not trait methods: a FrameSet is both traits, and a method on each would be ambiguous on it. `AnyObject::from_frame` is added; the wrappers hold `Box<dyn Frame>`, `Box<dyn Mapping>` and `FrameSet`. |
| Class hierarchy | `classes::class_is_a(class, ancestor) -> Option<bool>` over one static table; `None` means a name is not an AST class. Names are matched exactly, as C spells them. |
| Has-attribute | A provided method `Attributes::has_attribute(&mut self, name) -> bool`, true when `get_attribute` succeeds. |
| `Attributes` on a Mapping | `impl Attributes for dyn Mapping`, which coexists with the blanket impl for `T: Frame` (checked: the crate owns both traits, so the compiler sees `dyn Mapping` is not a `Frame`). Per-class links are hidden `Mapping` trait methods, as `Frame`'s are. |
| `UseDefs` on a Mapping | The port stores no `UseDefs` on a Mapping. It reads as `1` and unset, and setting or clearing it is the existing "not stored" error, as `Invert` on a Frame is; a `PLAN.md` row records it. |
| Warnings | `warnings()` is `Channel::warning_texts()`, the texts `astWarnings` reports for the most recent read or write. No library addition; the spec's section 9 item 2 is amended to say so (2026-12-15). |
| `AstError` and `instanceof` | The class is defined in `js/src/index.ts`. `init` registers its constructor with the module (`__setErrorClass`), and Rust constructs every `AstError` through it with `Reflect::construct`. No snippet module. |
| `FrameLike` and `MappingLike` arguments | wasm-bindgen's downcast of a `JsValue` to an exported class takes the object from JavaScript (0.2.130 `codegen.rs`: "which JS then gives up"), so it cannot be used on the caller's object. Each class exports hidden `__asFrame()` and `__asMapping()` methods that return a new copy; a union parameter is a `JsValue`, the binding calls the hidden method on it and downcasts the copy. The caller's object is only ever borrowed, the same object may be passed twice, and the copy is the one the ownership rule requires. A value with neither method is a `TypeError`. |
| `FrameSet` gets the Frame and Mapping methods | Two `macro_rules!` in `wasm.rs`, `frame_methods!` and `mapping_methods!`, each invoked for its own class and for `FrameSet`. |
| TypeScript types | `#[wasm_bindgen(unchecked_param_type = "...", unchecked_return_type = "...")]` on every `JsValue` parameter and return, and one `typescript_custom_section` for `FrameLike`, `MappingLike`, `FrameRef` and the result object shapes. |
| Validation | In the plain-Rust layer, returning `Fault::{Ast, Range, Type}`; `wasm.rs` maps each to its JavaScript error. The TypeScript layer validates nothing. |
| 64-bit integers | `getFitsK` and `setFitsK` use `bigint`; a `"long"` column is a `BigInt64Array`. |
| Typed properties | `class`, `naxes`, `nin`, `nout`, `nframe`, `base`, `current` (the last two settable), and `nrow`, `ncolumn` on `FitsTable`. Nothing else. |
| Callback error code | `ErrorCode::Inter`; the caller never sees it. |
| `wasm-opt` | Used when on `PATH`; `tools/build_js.sh --require-wasm-opt` (CI) fails without it. CI fails if `ast_js_bg.wasm` exceeds 4.5 MB. |
| Release tag | `js-v<version>`; the package starts at 0.1.0. |
| TypeScript minimum in `package.json` | `peerDependencies: { "typescript": ">=6.0" }`, marked optional in `peerDependenciesMeta`. |

## File Structure

```
crates/starlink-ast/src/classes.rs                 # new: class names of bare objects, the hierarchy table
crates/starlink-ast/src/attributes/mapping.rs      # grows: the chain for a real Mapping beside the Frame one
crates/starlink-ast/src/attributes/mapping_classes.rs  # new: the eleven Mapping classes' own links
crates/starlink-ast/src/attributes/public.rs       # has_attribute; impl Attributes for dyn Mapping
tools/oracle_fixtures/mapping_attr_strings_probe.c # new C probe
crates/starlink-ast/tests/mapping_attr_strings_oracle/cases.rs   # generated
crates/starlink-ast/tests/test_mapping_attr_strings.rs, test_classes.rs
crates/ast-js/Cargo.toml
crates/ast-js/src/lib.rs          # module list, Fault, re-exports
crates/ast-js/src/fault.rs        # Fault, argument checks
crates/ast-js/src/points.rs       # tran, tran_point, NaN contract
crates/ast-js/src/objects.rs      # Wrapped (the three roles), class dispatch, Native text, constructors
crates/ast-js/src/frameset.rs     # frame refs, find_ident, frame_attr, frame_is_a, set_frame_attributes
crates/ast-js/src/fits.rs         # put_cards, cards, tables, column data
crates/ast-js/src/wasm.rs         # #[wasm_bindgen] wrappers, wasm32 only
crates/ast-js/tests/*.rs          # native tests, one file per module, plus expected_values.rs
js/package.json, js/tsconfig.json, js/README.md
js/src/index.ts                   # init, initSync, AstError, version, re-exports
js/test/*.test.mjs, js/test/expected/*.json, js/test/readme_examples.ts (generated), js/bench/readout.mjs
tools/build_js.sh
.github/workflows/ci.yml, release.yml; docs/releasing.md; PLAN.md; CHANGELOG.md
```

## Review Focus

Each line names an input the spec implies and no section-10 test lists; the test that pins it is in the task named.

- **A freed object passed as an argument or called.** It throws an `Error` and the module stays usable; it must not trap the instance (Task 13, `freed.test.mjs`).
- **Zero points.** `tran` of arrays of length 0 returns the right number of empty arrays, and `tran([])` on a mapping with inputs is a `RangeError` (Task 8).
- **An output array that is also an input** (`tran([x, y], true, [x, y])`). The inputs are copied before anything is written, so the result equals that of separate arrays (Task 8 natively by construction; Task 13 in Node).
- **A frame reference that is not a positive whole number or `"base"`/`"current"`** (`0`, `1.5`, `nframe + 1`, `"Base"`, `NaN`). A `RangeError` before the library is called, never frame 1 by truncation (Task 10).
- **A transform in a direction the mapping lacks** (`tran(points, false)` on a forward-only PolyMap). An `AstError` with the library's code, not arrays of `NaN` (Task 8).

---

## Stage 1: library additions (`u/timj/js-api-1-library`)

### Task 1: Class names, `AnyObject::from_frame`, error code names

**Files:**
- Create: `crates/starlink-ast/src/classes.rs`; Modify: `crates/starlink-ast/src/lib.rs` (`pub mod classes;`)
- Modify: `crates/starlink-ast/src/serial/mod.rs` (beside `from_mapping`, line 2581), `crates/starlink-ast/build.rs` (beside `as_raw`, line 281)
- Modify: `CHANGELOG.md`, `docs/audits/c-docs/ledger.tsv`
- Test: `crates/starlink-ast/tests/test_classes.rs`, added to `tests/serial/main.rs`

**Interfaces:**
- Produces:
  - `pub fn classes::mapping_class_name(mapping: &dyn Mapping) -> &'static str` (public face of `serial::mapping_class_name`)
  - `pub fn classes::frame_class_name(frame: &dyn Frame) -> &'static str` (of `serial::frame_class_name(frame.as_any())`)
  - `pub fn AnyObject::from_frame(frame: &dyn Frame) -> Option<AnyObject>`: the inverse of `as_frame`, built with `for_each_class!` over the `frame`, `both` and `boxed` lists as `from_mapping` is over its lists
  - `pub fn ErrorCode::c_name(self) -> &'static str`, generated: `ErrorCode::Badin.c_name() == "AST__BADIN"`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn class_names_of_bare_objects() {
    let zoom: Box<dyn Mapping> = Box::new(ZoomMap::new(2, 2.5).unwrap());
    assert_eq!(classes::mapping_class_name(zoom.as_ref()), "ZoomMap");
    let sky: Box<dyn Frame> = Box::new(SkyFrameBuilder::new().build().unwrap());
    assert_eq!(classes::frame_class_name(sky.as_ref()), "SkyFrame");
    let basic = BasicFrameBuilder::new(2).build().unwrap();
    assert_eq!(classes::frame_class_name(&basic), "Frame");
}

#[test]
fn from_frame_round_trips_every_frame_class() {
    // One object per class from tests/fixtures/serialisation: read it, take as_frame(),
    // wrap with from_frame, and compare the two Native dumps byte for byte.
    // A class for which as_frame() is Some and from_frame() is None fails the test.
}

#[test]
fn error_codes_have_their_c_names() {
    assert_eq!(ErrorCode::Badin.c_name(), "AST__BADIN");
    assert_eq!(ErrorCode::Badat.c_name(), "AST__BADAT");
    // every variant: from_raw(code.as_raw()) is the same variant and c_name() starts with "AST__"
}
```

- [ ] **Step 2:** Run `cargo test -p starlink-ast --test serial test_classes::`; expected: does not compile (`classes` not found).
- [ ] **Step 3:** Implement the four items. Beside `from_frame`, add the unit test `any_object_from_frame_covers_as_frame` in `serial`'s tests, the twin of `any_object_from_mapping_covers_as_mapping`. `c_name` is written by `build.rs` from the message file's own names, not derived from the variant name (`ThreeDfset` is `AST__3DFSET`).
- [ ] **Step 4:** Run the tests and `cargo test -p starlink-ast --test meta`; expected: PASS.
- [ ] **Step 5:** Commit: "Name the class of a bare Frame or Mapping and wrap a Frame as an AnyObject".

### Task 2: The class hierarchy

**Files:**
- Modify: `crates/starlink-ast/src/classes.rs`, `crates/starlink-ast/src/serial/mod.rs` (`AnyObject::is_a`, and a unit test beside `for_each_class!`), `CHANGELOG.md`, the ledger row for `astIsA<Class>` (line 333), `.github/workflows/ci.yml`, `CLAUDE.md`
- Create: `tools/oracle_fixtures/check_class_parents.sh`, `crates/starlink-ast/examples/class_parents.rs`
- Test: `crates/starlink-ast/tests/test_classes.rs`

**Interfaces:**
- Produces:
  - `pub fn classes::class_is_a(class: &str, ancestor: &str) -> Option<bool>`: `None` when either name is not an AST class; `Some(true)` when `class` is `ancestor` or derives from it
  - `pub fn AnyObject::is_a(&self, class: &str) -> Option<bool>`, which is `class_is_a(self.class_name(), class)`, with `#[doc(alias = "astIsA")]`

The table has one row per class: its name and its parents.
Parents are C's (`reference/starlink-ast/src/<class>.h`, the `astDERIVED` parent of each), with the port's one difference: a Frame class's parent is `Frame` and `Frame`'s is `Object`, not `Mapping`; `FrameSet` and `Region` have both `Frame` and `Mapping`.
The concrete-to-concrete links are `ChebyMap`→`PolyMap`, `DSBSpecFrame`→`SpecFrame`, `SpecFluxFrame`→`CmpFrame`, `Plot`→`FrameSet`, `Plot3D`→`Plot`, `FitsTable`→`Table`→`KeyMap`, each Stc class→`Stc`→`Region`, and each Channel class→`Channel`.
`Object` is every class's root.
Read the parents from the C headers, not from this list.
The doc comment on `class_is_a` says that the table is AST's documented class tree, and that a name in it need not be a Rust type or trait: `Object` is a row of the table and nothing else, since the port has no `Object` trait.

Three checks keep the table right when a class is added:

- **The class is in the table.** The unit test over `for_each_class!` below fails for a class the serializer knows and the table lacks, and a class cannot be read or written without being in `for_each_class!`.
- **Its traits are right.** The same test holds its `Mapping`, `Frame` and `Region` answers to the list the class is in.
- **Its parent is right.** `tools/oracle_fixtures/check_class_parents.sh` reads each class's parent from the first member of its `Ast<Class>` struct in `reference/starlink-ast/src/<class>.h`, prints the table through a `starlink-ast` example (`examples/class_parents.rs`), and fails on any class whose parents differ, apart from the one named difference (a Frame's parent is not `Mapping`). It needs the submodule, so it runs in CI's `fixture-mirror` job, which has it, and by hand; it has no skip mode, and fails if the headers are absent.

Add to `CLAUDE.md`'s "Adding a new Mapping / Frame / Region" a step: give the class its row in `classes.rs`'s table, with its C parent.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn is_a_follows_the_hierarchy() {
    assert_eq!(classes::class_is_a("DSBSpecFrame", "SpecFrame"), Some(true));
    assert_eq!(classes::class_is_a("DSBSpecFrame", "Frame"), Some(true));
    assert_eq!(classes::class_is_a("DSBSpecFrame", "Mapping"), Some(false));
    assert_eq!(classes::class_is_a("ChebyMap", "PolyMap"), Some(true));
    assert_eq!(classes::class_is_a("PolyMap", "ChebyMap"), Some(false));
    assert_eq!(classes::class_is_a("FrameSet", "Frame"), Some(true));
    assert_eq!(classes::class_is_a("FrameSet", "Mapping"), Some(true));
    assert_eq!(classes::class_is_a("Plot3D", "FrameSet"), Some(true));
    assert_eq!(classes::class_is_a("Box", "Region"), Some(true));
    assert_eq!(classes::class_is_a("ZoomMap", "Object"), Some(true));
    assert_eq!(classes::class_is_a("SkyFrame", "SpecFrame"), Some(false));
    assert_eq!(classes::class_is_a("SkyFrame", "Skyframe"), None);
    assert_eq!(classes::class_is_a("Nonsense", "Frame"), None);
}
```

and, as a unit test in `serial` over `for_each_class!`: for every class, `class_is_a(name, "Mapping")` is true exactly for the `mapping`, `both` and `boxed` lists and `class_is_a(name, "Frame")` exactly for the `frame`, `both` and `boxed` lists, and every `AnyObject` class name is in the table; so the table agrees with `as_mapping` and `as_frame` wherever they answer.
A third assertion: `class_is_a(name, "Region")` is true exactly where `regions::as_region` answers for the class.

- [ ] **Step 2:** Run; expected: FAIL to compile.
- [ ] **Step 3:** Implement the table and the two functions.
- [ ] **Step 3a:** Write `check_class_parents.sh` and the example, add the script to the `fixture-mirror` job in `.github/workflows/ci.yml`, and add the `CLAUDE.md` step. Run the script; expected: PASS. Change one parent in the table (`ChebyMap` to `Mapping`); expected: FAIL naming `ChebyMap`. Restore it.
- [ ] **Step 4:** Run `cargo test -p starlink-ast --test serial test_classes::` and `cargo test -p starlink-ast --lib serial::`; expected: PASS.
- [ ] **Step 5:** Commit: "Test an object's class against its ancestors".

### Task 3: `has_attribute`

**Files:**
- Modify: `crates/starlink-ast/src/attributes/public.rs`, `CHANGELOG.md`, the ledger row for `astHasAttribute` (line 316: `rust_item` becomes `Attributes::has_attribute`, `reason` emptied)
- Test: the existing attribute-strings test file in `tests/frames/` (find it with `rg -l set_attributes crates/starlink-ast/tests`)

**Interfaces:**
- Produces: `fn has_attribute(&mut self, name: &str) -> bool` on `Attributes`, a provided method, `#[doc(alias = "astHasAttribute")]`.
  C's is `astGetAttrib` with error reporting off, true when it succeeds (`object.c` `HasAttribute`); read it and match it, including what it answers for a blank name.

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn has_attribute_is_true_where_get_succeeds() {
    let mut sky = SkyFrameBuilder::new().build().unwrap();
    assert!(sky.has_attribute("Equinox"));
    assert!(sky.has_attribute(" equinox "));
    assert!(sky.has_attribute("IsLatAxis(2)"));
    let mut basic = BasicFrameBuilder::new(2).build().unwrap();
    assert!(!basic.has_attribute("Equinox"));
    assert!(!basic.has_attribute("Eqinox"));
    assert!(!basic.has_attribute("IsLatAxis(1)"));
    assert!(!basic.has_attribute("RefCount")); // get fails in the port
    let mut chan = FitsChan::new().unwrap();
    assert!(chan.has_attribute("Encoding"));
    assert!(!chan.has_attribute("Equinox"));
}
```

- [ ] **Step 2:** Run; expected: FAIL to compile.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run with `--features attribute-strings`; expected: PASS. Run `cargo clippy -p starlink-ast --lib -- -D warnings` (default features); expected: clean.
- [ ] **Step 5:** Commit: "Add Attributes::has_attribute".

### Task 4: (removed)

There is no Task 4: it added a library method that collected a FitsChan's `ASTWARN` blocks, and `Channel::warning_texts` already gives the warnings as a list.
The later tasks keep their numbers.

### Task 5: Attributes by name on a standalone Mapping: the Mapping and Object links, and the C probe

**Files:**
- Modify: `crates/starlink-ast/src/attributes/mapping.rs`, `attributes/object.rs`, `attributes/public.rs`, `attributes/mod.rs` (module doc: the classes covered), `crates/starlink-ast/src/mappings/mod.rs` (hidden trait methods, after `clear_report`, line 837), `crates/starlink-ast/src/frames/frameset.rs`, `plot/forward.rs`, `plot3d/forward.rs` (overrides), `CHANGELOG.md`, `PLAN.md` (the `UseDefs` row)
- Create: `tools/oracle_fixtures/mapping_attr_strings_probe.c`, `crates/starlink-ast/tests/mapping_attr_strings_oracle/cases.rs` (generated), `crates/starlink-ast/tests/test_mapping_attr_strings.rs` in `tests/mappings/main.rs`

**Interfaces:**
- Produces, on `trait Mapping`, `#[doc(hidden)] #[cfg(feature = "attribute-strings")]`, each defaulting to the Mapping link below:
  - `fn map_attr_vset(&mut self, assignments: &[String], text: &str) -> AstResult<()>` (default: `map_attr_set` on each in turn)
  - `fn map_attr_set(&mut self, setting: &str) -> AstResult<()>`
  - `fn map_attr_get(&self, name: &str) -> AstResult<String>`
  - `fn map_attr_test(&self, name: &str) -> AstResult<bool>`
  - `fn map_attr_clear_list(&mut self, names: &str) -> AstResult<()>` (default: `map_attr_clear` on each name)
  - `fn map_attr_clear(&mut self, name: &str) -> AstResult<()>`
- Produces, in `attributes/mapping.rs`, generic over `M: Mapping + ?Sized`: `pub(crate) fn real_mapping_set`, `real_mapping_get`, `real_mapping_test`, `real_mapping_clear`, the port of `mapping.c`'s four functions for an object that stores Mapping flags, ending in the Object link.
- Produces: `impl Attributes for dyn Mapping` in `public.rs`, shaped as the `T: Frame` impl is, over the `map_attr_*` methods.
- `FrameSet`, `Plot` and `Plot3D` override all six to call their `Frame::attr_*` twins, so a FrameSet reached as a `dyn Mapping` keeps its integrity and its Frame attributes.
- The defaults return `attributes::not_supported` when `regions::as_region(self)` is `Some`: Regions wait for their own chain.

The existing `mapping_set` and its three siblings serve a Frame, which stores no Mapping flags, and are unchanged.
The new ones read and write the real attributes: `Invert` (`set_invert`, `clear_invert`, `test_invert`, `is_inverted`), `Report`, and the read-only `Nin`, `Nout`, `IsLinear`, `IsSimple`, `TranForward`, `TranInverse` from the trait.
Port each branch from `mapping.c` `SetAttrib`, `GetAttrib`, `TestAttrib` and `ClearAttrib`, in C's order, including what `Nin` and `TranForward` answer on an inverted Mapping.
The Object link for a Mapping implements `ObjectRead` and `ObjectAttrs` for `dyn Mapping` over `id` and `ident`; `obj_use_defs` is `true`, `obj_test_use_defs` is `false`, and the two `UseDefs` writers return `not_stored`.
Document it where a user of the port will read it: the `Attributes` trait's doc comment lists the errors that have no C counterpart, and gains setting or clearing `UseDefs` on a Mapping that is not a Frame or a Region, which stores none here and which no Mapping reads; the `attributes` module doc and the `PLAN.md` row say the same.

- [ ] **Step 1: Write the probe.**
  `mapping_attr_strings_probe.c`, on the model of `attr_strings_probe.c` (same case format, same build line from `tools/oracle_fixtures/README.md`), over a `UnitMap`, a `ShiftMap`, a `PermMap` with unequal `Nin` and `Nout`, a `MatrixMap`, a series `CmpMap` and an inverted `ShiftMap`.
  For each: `astGetC` of `Class`, `Nin`, `Nout`, `Invert`, `Report`, `IsLinear`, `IsSimple`, `TranForward`, `TranInverse`, `ID`, `Ident`; `astTest` of each; `astSet` of `Invert=1`, `Report=1`, `ID=x`, `Ident=y` followed by the gets again; `astClear` of each followed by the tests; and the error text of `astSet` on `Nin=3`, of `astGetC` on `Zoom` (a name the class lacks), and of `astClear` on `Nout`.
  Every value is text.
- [ ] **Step 2:** Rebuild the reference library if its build is older than the pin (`cmake --build reference/starlink-ast/build`), build and run the probe with the forced rpath (`-Wl,-rpath,$PWD/build -Wl,--disable-new-dtags`), and write `cases.rs`.
- [ ] **Step 3: Write the failing test.** `test_mapping_attr_strings.rs` builds each probe case's Mapping, holds it as `Box<dyn Mapping>`, applies the case's operations through `Attributes`, and asserts each result and each error's code and message lines equal the case's, byte for byte, with no skip list. Also:

```rust
#[test]
fn a_frameset_as_a_mapping_keeps_its_frame_chain() {
    let mut fs: Box<dyn Mapping> = Box::new(/* FrameSet over a SkyFrame */);
    fs.set_attributes("System=Galactic").unwrap();
    assert_eq!(fs.get_attribute("System").unwrap(), "GALACTIC");
    assert_eq!(fs.get_attribute("Class").unwrap(), "FrameSet");
}

#[test]
fn use_defs_on_a_mapping_reads_as_default_and_is_not_stored() {
    let mut m: Box<dyn Mapping> = Box::new(UnitMap::new(1).unwrap());
    assert_eq!(m.get_attribute("UseDefs").unwrap(), "1");
    assert!(!m.test_attribute("UseDefs").unwrap());
    assert!(m.set_attributes("UseDefs=0").is_err());
}
```

- [ ] **Step 4:** Run `cargo test -p starlink-ast --test mappings test_mapping_attr_strings::`; expected: FAIL to compile.
- [ ] **Step 5:** Implement. If a probe case's `UseDefs` or any other answer differs from C because the port lacks the state, exclude that one operation in a named list with its reason and add its `PLAN.md` row; do not relax the comparison.
- [ ] **Step 6:** Run the test, `--test meta`, and `tools/oracle_fixtures/check_probes_fresh.sh` (register the new probe as its README section describes); expected: PASS.
- [ ] **Step 7:** Commit: "Reach a standalone Mapping's attributes by name".

### Task 6: The eleven Mapping classes' own attributes

**Files:**
- Create: `crates/starlink-ast/src/attributes/mapping_classes.rs`
- Modify: the eleven class files under `crates/starlink-ast/src/mappings/` (`zoom.rs`, `lutmap.rs`, `polymap.rs`, `chebymap.rs`, `wcsmap.rs`, `winmap.rs`, `pcdmap.rs`, `sphmap.rs`, `grismmap.rs`, `mathmap/`, `splinemap.rs`, `intramap.rs`) to override the four `map_attr_*` methods; the probe and its `cases.rs`; `attributes/mod.rs` module doc; `CHANGELOG.md`
- Test: `crates/starlink-ast/tests/test_mapping_attr_strings.rs`

**Interfaces:**
- Consumes: Task 5's `map_attr_*` methods and `real_mapping_*` functions.
- Produces: `pub(crate) fn <class>_set`, `_get`, `_test`, `_clear` for each of `zoommap`, `lutmap`, `polymap`, `wcsmap`, `winmap`, `pcdmap`, `sphmap`, `grismmap`, `mathmap`, `splinemap`, `intramap`, each handling the names its C `SetAttrib` handles and ending in `real_mapping_*`.
  `ChebyMap` calls `polymap_*`, as C's ChebyMap inherits PolyMap's.

Before writing a class, open its C file and list the names in `SetAttrib`, `GetAttrib`, `TestAttrib` and `ClearAttrib`: which are read-only, which are per-axis (`PcdCen(axis)`, `PVi_m`, `WcsAxis(lonlat)`), and how each value is formatted.
The names come from the C, not from the spec's list.
Each name maps to the class's existing typed accessor; where a typed accessor is missing, add it to the class with its own unit test, and do not parse or store in the attributes module.

- [ ] **Step 1: Extend the probe**, one class at a time, with every name of that class: get, test, set to a value exactly representable in binary (`2.5`, `0.25`, small integers), get again, clear, test again, plus the error text of a set on each read-only name and of an out-of-range axis index. Build each object as `attr_test_clear_probe.c` builds its own (the same constructors and values serve). Regenerate `cases.rs`.
- [ ] **Step 2:** Extend `build()` in the test for the new cases; run; expected: FAIL, each new class answering "unknown attribute".
- [ ] **Step 3:** Implement class by class, running the test after each; commit per class or per pair ("Reach ZoomMap and LutMap attributes by name", and so on).
- [ ] **Step 4:** Add the completeness test: every C file with a `SetAttrib` whose class is a Mapping has an override of `map_attr_set` (the list is asserted in the test, one line per class, so a new class cannot be left out silently).
- [ ] **Step 5:** Run `cargo test -p starlink-ast --test mappings`, `--test meta`, `cargo run --release -p ast-bench -- bits --base main`; expected: PASS, no bits changed.
- [ ] **Step 6:** Commit; update the `PLAN.md` JavaScript row to say the library additions have landed.

---

## Stage 2: the NaN protocol (`u/timj/js-api-2-nan`)

### Task 7: Settle `transform_into_nan`

**Files:**
- Modify: `docs/issues/bad-value-and-nan-cost.md`, `PLAN.md` (the row at line 372), and whatever the decision changes
- Create: `docs/perf/2026-12-<dd>-nan-protocol.tsv`

**Interfaces:**
- Produces: the decision Task 8 codes against, written in `docs/issues/bad-value-and-nan-cost.md` under a heading "Decision".

- [ ] **Step 1: Audit.** List the Mapping classes that override `transform_into_nan` (`rg -n "fn transform_into_nan" crates/starlink-ast/src`). For each, record in the document whether its body shares one kernel with `transform_into` or repeats arithmetic. A repeated kernel is a defect whichever way the decision goes.
- [ ] **Step 2: Measure.** `cargo run --release -p ast-bench -- run --set bench --nan` and `-- sweep --nan`, three runs each, at 1, 4096 and 1 000 000 points, including a FitsChan-read chain (`--set-file` with the `wcsconv` inputs); record `rust ns/pt` against `nan ns/pt` in the TSV.
- [ ] **Step 3: Check agreement.** `cargo run --release -p ast-bench -- bits --base main`; expected: no differing bits.
- [ ] **Step 4: Apply the rule.** The protocol stays if `nan ns/pt` is at least 10% faster (the bench's `SLOWDOWN_THRESHOLD`) than `rust ns/pt` on at least one of the viewer shapes and slower on none; otherwise it goes. Write the figures and the outcome under "Decision" and **stop for the user to confirm**: this is the design question the spec leaves open, and removing a trait method is theirs to approve.
- [ ] **Step 5: Carry it out.**
  If it stays: add a `meta` test that every class that overrides `transform_into_nan` calls a kernel `transform_into` also calls (by a source check on the files of step 1, listed in the test), fix any repeated kernel found in step 1, and document `transform_into_nan` as the entry for callers that hold `NaN`.
  If it goes: remove the trait method and its overrides, `ast-bench`'s `--nan` column, and the document's open question; `bits --base main` must still pass.
- [ ] **Step 6:** `cargo run --release -p ast-bench -- compare --set bench --base main`; expected: no slowdown. Commit; mark the `PLAN.md` row DONE with the outcome.

---

## Stage 3: the binding's plain-Rust layer (`u/timj/js-api-3-binding`)

Everything here compiles and is tested natively.
The layer takes and returns Rust types only; `wasm.rs` (Stage 4) is the only file that names `JsValue`.

### Task 8: The crate, faults and points

**Files:**
- Create: `crates/ast-js/Cargo.toml`, `src/lib.rs`, `src/fault.rs`, `src/points.rs`, `tests/test_points.rs`
- Modify: root `Cargo.toml` (`[workspace.dependencies]`: `wasm-bindgen = "=0.2.130"`, `js-sys = "=0.3.107"`), `crates/ast-plotter-wasm/Cargo.toml` (`wasm-bindgen = { workspace = true }`), `crates/starlink-ast/Cargo.toml` if its `js-sys` line can take the workspace pin, `tools/build_plotter.sh` (read the pin from the root `Cargo.toml`)

`Cargo.toml`: `name = "ast-js"`, `publish = false`, `[lib] name = "ast_js"`, `crate-type = ["cdylib", "rlib"]`, `starlink-ast` by path with `attribute-strings`, `wasm-bindgen` and `js-sys` under `[target.'cfg(target_arch = "wasm32")'.dependencies]`, `[lints] workspace = true`.

**Interfaces:**
- Produces:

```rust
pub enum Fault { Ast(AstError), Range(String), Type(String), Unsupported(String) }
impl From<AstError> for Fault
pub type Outcome<T> = Result<T, Fault>;

/// Transform `inputs` (one slice per axis, `NaN` for bad) into `outputs`.
pub fn tran(mapping: &dyn Mapping, inputs: &[&[f64]], forward: bool, outputs: &mut [&mut [f64]]) -> Outcome<()>;
/// The number of arrays `tran` takes and returns in that direction.
pub fn tran_counts(mapping: &dyn Mapping, forward: bool) -> (usize, usize);
/// One point, on the stack for up to 8 axes each way.
pub fn tran_point(mapping: &dyn Mapping, point: &[f64], forward: bool, out: &mut [f64]) -> Outcome<()>;
```

`Fault::Unsupported` is the plain `Error` of section 3 (a class this release has no wrapper for).
`tran` checks before calling the library: `inputs.len()` and `outputs.len()` against `tran_counts`, and every array's length against the first; a mismatch is `Fault::Range` naming what was given and what was wanted.
The body after the checks is Task 7's outcome: `transform_into_nan` with no pass, or `transform_into` followed by one pass turning `BAD_VALUE` into `NaN`.
No other value is changed.

- [ ] **Step 1: Write the failing tests** (`tests/test_points.rs`):

```rust
#[test] fn bad_values_are_nan_both_ways()        // ZoomMap: NaN in → NaN out; a WcsMap point off the projection → NaN, never BAD_VALUE
#[test] fn bad_value_never_escapes()             // every output of a 1000-point sky transform satisfies v != BAD_VALUE
#[test] fn no_other_value_changes()              // ShiftMap output bits equal Mapping::transform's, bit for bit
#[test] fn unequal_counts_follow_the_direction() // PermMap::new(&[1,2], &[1,2,-1], &[7.5]): 2 in, 3 out forward with third == 7.5; 3 in, 2 out inverse
#[test] fn wrong_count_is_a_range_fault()        // 3 arrays into a 2-input map; message names 3 and 2
#[test] fn ragged_lengths_are_a_range_fault()
#[test] fn wrong_output_shape_is_a_range_fault()
#[test] fn zero_points_transform_to_zero_points()
#[test] fn missing_direction_is_an_ast_fault()   // a PolyMap with no inverse, forward == false: Fault::Ast with the library's code
#[test] fn tran_point_matches_tran()             // same bits as tran on arrays of length 1
```

- [ ] **Step 2:** Run `cargo test -p ast-js`; expected: FAIL to compile.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `cargo test -p ast-js` and `cargo test -p ast-plotter-wasm`; expected: PASS.
- [ ] **Step 5:** Commit: "Add the ast-js crate with the transform marshaling".

### Task 9: Objects: roles, class dispatch, Native text, constructors

**Files:**
- Create: `crates/ast-js/src/objects.rs`, `tests/test_objects.rs`

**Interfaces:**
- Consumes: Task 1's `classes::*` and `AnyObject::from_frame`, Task 2's `class_is_a`, Task 5's `impl Attributes for dyn Mapping`.
- Produces:

```rust
pub enum Wrapped { FrameSet(FrameSet), Frame(Box<dyn Frame>), Mapping(Box<dyn Mapping>) }
/// The wrapper for an object a Channel read returned.
pub fn wrap(object: AnyObject) -> Outcome<Wrapped>;
pub fn from_native(text: &str) -> Outcome<Wrapped>;
pub fn frame_to_any(frame: &dyn Frame) -> Outcome<AnyObject>;       // Fault::Unsupported when from_frame is None
pub fn mapping_to_any(mapping: &dyn Mapping) -> Outcome<AnyObject>;
pub fn to_native(object: &AnyObject, comment: bool, full: i32) -> Outcome<String>;
pub fn is_a(class: &'static str, name: &str) -> Outcome<bool>;       // Fault::Range for a name that is no class
pub fn attr_text(value: AttrValue<'_>) -> String;                    // the text setAttr gives the attribute
pub fn set_attr<T: Attributes + ?Sized>(target: &mut T, name: &str, value: AttrValue<'_>) -> Outcome<()>;
pub enum AttrValue<'a> { Text(&'a str), Number(f64), Bool(bool) }
pub fn new_frame(naxes: f64, options: &str) -> Outcome<Box<dyn Frame>>;
pub fn sky_frame(options: &str) -> Outcome<Box<dyn Frame>>;          // and spec_frame, time_frame
pub fn cmp_frame(a: &dyn Frame, b: &dyn Frame, options: &str) -> Outcome<Box<dyn Frame>>;
pub fn unit_map(ncoord: f64) -> Outcome<Box<dyn Mapping>>;           // and shift_map, zoom_map, win_map,
    // matrix_map(nin, nout, elements), diagonal_map, perm_map(inperm, outperm, constants), lut_map(lut, start, inc),
    // series(a, b), parallel(a, b)
pub fn map_split(mapping: &dyn Mapping, in_axes: &[f64]) -> Outcome<Option<(Vec<usize>, Box<dyn Mapping>)>>;
pub fn pick_axes(frame: &dyn Frame, axes: &[f64]) -> Outcome<(Box<dyn Frame>, Box<dyn Mapping>)>;
```

`wrap` dispatches in this order: the `FrameSet` variant is `Wrapped::FrameSet`; `Plot`, `Plot3D` and anything `as_region` answers for are `Fault::Unsupported("<Class> objects are not supported in this release")`; then `into_frame`, then `into_mapping`; anything left (KeyMap, Table, FitsTable, a Channel) is `Fault::Unsupported`.
A Region answers `into_mapping`, so the Region test must come first.
Each constructor applies `options` with `set_attributes` when it is not empty, as the C constructors apply theirs.
`attr_text` formats a number as JavaScript prints it (ECMAScript's `Number::toString` layout over Rust's shortest round-trip digits, `NaN` and the infinities spelled as JavaScript spells them) and a boolean as `1` or `0`.
`set_attr` applies the text with `set_attribute`, C's `astSetC`, so it is one assignment whatever the value's commas.
`matrix_map` takes `nout * nin` elements row-major and faults `Range` on any other length; `perm_map` passes `astPermMap`'s rules through unchanged.
Every count, axis index and PermMap entry is an `f64`, converted by `whole::{to_usize, to_usizes, to_i64s}`, which fault `Range` for anything that is not a whole number of the integer type: wasm-bindgen truncates and wraps a number given for an integer parameter (1.5 to 1, `NaN` to 0, -1 to 4294967295).

- [ ] **Step 1: Write the failing tests**: `wrap` of a FrameSet, a SkyFrame, a ZoomMap, and of a Circle, a Plot and a KeyMap (`Unsupported`, message naming the class); `from_native` of `tests/fixtures/wcsconv/inputs/lsst.ast` is a `FrameSet`; `to_native(from_native(text))` equals a `NativeChannel` write of the same object, byte for byte; `is_a("DSBSpecFrame", "SpecFrame")` true, `("SkyFrame", "Mapping")` false, `("FrameSet", "Mapping")` true, `("SkyFrame", "skyframe")` a `Range` fault; `sky_frame("System=Galactic")` reads back `System` as `GALACTIC`; `sky_frame("Nonsense=1")` is `Fault::Ast` with `ErrorCode::Badat`; each mapping constructor's `nin`, `nout` and one transformed point; `perm_map(&[1,2], &[1,2,-1], &[7.5])`; `lut_map` forward and inverse; `matrix_map(2, 3, &[..5 elements..])` a `Range` fault; `set_attr_value("Epoch", Number(2020.5)) == "Epoch=2020.5"`, `Number(1e21) == "...=1e21"`, `Bool(true) == "...=1"`; a Mapping's `Zoom` set and read by name through a `Box<dyn Mapping>`; `series(m, m)` leaves `m` unchanged and usable.
- [ ] **Step 2:** Run; expected: FAIL to compile.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `cargo test -p ast-js`; expected: PASS.
- [ ] **Step 5:** Commit: "Dispatch objects to their JavaScript roles and construct Frames and Mappings".

### Task 10: FrameSet helpers

**Files:**
- Create: `crates/ast-js/src/frameset.rs`, `tests/test_frameset.rs`

**Interfaces:**
- Produces:

```rust
pub enum Which<'a> { Number(f64), Name(&'a str) }
/// Checks `which` against the FrameSet: a whole number from 1 to nframe, or exactly "base" or "current".
pub fn frame_ref(frameset: &FrameSet, which: Which<'_>) -> Outcome<FrameRef>;
pub fn axis(naxes: usize, axis: f64) -> Outcome<usize>;              // 1-based, whole, in range, else Fault::Range
pub fn find_ident(frameset: &FrameSet, ident: &str) -> Option<usize>;
pub fn frame_attr(frameset: &mut FrameSet, which: FrameRef, name: &str) -> Outcome<String>;
pub fn frame_is_a(frameset: &FrameSet, which: FrameRef, class: &str) -> Outcome<bool>;
pub fn set_frame_attributes(frameset: &mut FrameSet, which: FrameRef, settings: &str) -> Outcome<()>;
pub fn add_frame(frameset: &mut FrameSet, anchor: FrameRef, map: Box<dyn Mapping>, frame: Box<dyn Frame>) -> Outcome<()>;
```

`find_ident` compares each Frame's `Ident` with `ident` exactly, in index order, and returns the first; it applies no trimming, so the primary description is found with `" "` as a FitsChan read writes it (confirm what the read writes and state it in the doc comment).
`frame_attr` is `frame_mut(which)` then `get_attribute`, and changes nothing.
`set_frame_attributes` is section 9 item 10: record `current_index()` and `test_current()`, `set_current(which)`, `set_attributes(settings)`, then restore with `set_current` or `clear_current`, on success and on failure, returning the settings' error.
`add_frame` calls `FrameSet::add_frameset` when `frame.as_frameset()` is `Some`, as `astAddFrame` merges a FrameSet, and `FrameSet::add_frame` otherwise.

- [ ] **Step 1: Write the failing tests**, on a FrameSet read from a header with alternate axes (find one with `rg -l "CTYPE1A" crates/starlink-ast/tests/fixtures/wcsconv/inputs`):

```rust
#[test] fn frame_ref_accepts_only_whole_in_range_numbers_and_the_two_names()
    // 1 and nframe Ok; 0, 1.5, nframe+1, NaN, -1, "Base", "" are Fault::Range
#[test] fn find_ident_selects_the_alternate_description()   // "A" → its index; "Q" → None
#[test] fn frame_attr_reads_in_place()                      // every index: Ident, Domain, System; current_index unchanged; Native dump of the FrameSet unchanged
#[test] fn frame_attr_answers_for_the_frame_not_the_frameset()  // frame_attr(Current, "Class") == "SkyFrame"; fs.get_attribute("Class") == "FrameSet"
#[test] fn frame_is_a_follows_the_hierarchy()
#[test] fn set_frame_attributes_equals_the_three_calls()
    // for "System=Galactic" (remaps) and "Label(1)=x" (does not): Native dump equals that of a clone
    // on which set_current, set_attributes, set_current were called separately
#[test] fn set_frame_attributes_restores_current_on_failure() // "Nonsense=1": Err, current_index and test_current as before
#[test] fn set_frame_attributes_restores_an_unset_current()   // test_current false before → false after
#[test] fn add_frame_merges_a_frameset_as_c_does()            // nframe grows by the added FrameSet's nframe
```

- [ ] **Step 2:** Run; expected: FAIL to compile.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `cargo test -p ast-js`; expected: PASS.
- [ ] **Step 5:** Commit: "Add the FrameSet helpers of the JavaScript binding".

### Task 11: FitsChan and FitsTable marshaling

**Files:**
- Create: `crates/ast-js/src/fits.rs`, `tests/test_fits.rs`

**Interfaces:**
- Consumes: `Channel::warning_texts` for `warnings()`; the binding adds nothing to it.
- Produces:

```rust
pub fn new_fitschan(options: &str) -> Outcome<FitsChan>;
pub fn put_card_array(chan: &mut FitsChan, cards: &[String]) -> Outcome<()>;   // putFits of each in turn, then Card = 1, as astPutCards leaves it
pub fn cards(chan: &mut FitsChan) -> Outcome<Vec<String>>;                     // every card, Card restored
pub fn read(chan: &mut FitsChan) -> Outcome<Option<Wrapped>>;
pub fn write(chan: &mut FitsChan, object: &AnyObject) -> Outcome<usize>;
pub fn tables_to_keymap(tables: &[(String, &FitsTable)]) -> Outcome<KeyMap>;   // for put_tables
pub fn tables_from_keymap(tables: Option<KeyMap>) -> Outcome<Vec<(String, FitsTable)>>;
pub fn column_type(name: &str) -> Outcome<AstType>;   // "byte" | "short" | "int" | "long" | "float" | "double" | "string"
pub fn new_table(header: Option<&mut FitsChan>) -> Outcome<FitsTable>;
pub fn column_names(table: &FitsTable) -> Vec<String>;
```

`putCards` of one string is `FitsChan::put_cards` unchanged.
Check what `astPutCards` does to `Card` in `fitschan.c` and make the array form end the same way.
Column data crosses as `ColumnData` directly; `wasm.rs` converts typed arrays to its variants.

- [ ] **Step 1: Write the failing tests**: a header given as one concatenated string and as an array of its cards gives FitsChans whose `cards()` are equal and whose `card()` positions are equal; `cards()` leaves `card()` where it was, at the start, in the middle and at the end; `read` of a header gives `Wrapped::FrameSet` and a second `read` gives `None`; `read` of an unreadable header (reuse one from the FitsChan error tests) is `Fault::Ast` with that test's code; a FITS → FrameSet → Native → FrameSet → FITS round trip gives the same cards as FITS → FrameSet → FITS; `write` of an object the encoding cannot represent returns 0; a `-TAB` header (the fixture of the existing `-TAB` read test) reads with tables put up front through `tables_to_keymap`, and with the same tables from a Rust `TableSource`, to FrameSets with equal Native dumps; `column_type("long")` is `AstType::KInt` and `column_type("quad")` a `Range` fault; a table built with `add_column` and `put_column_data` for each of the seven types returns the same data; the `FitsTable` put into a FitsChan is unchanged and usable after; `warning_texts()` after a read that raises a warning (reuse the header of an existing warnings test) holds that warning's text, is empty after a following read that raises none, and is empty with `ReportLevel=0`.
- [ ] **Step 2:** Run; expected: FAIL to compile.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `cargo test -p ast-js`, the clippy binary with `-p ast-js --all-targets -- -D warnings`; expected: PASS.
- [ ] **Step 5:** Commit: "Marshal FITS cards and tables for the JavaScript binding". Update the `PLAN.md` row.

---

## Stage 4: the package (`u/timj/js-api-4-package`)

### Task 12: The wasm-bindgen wrappers, the TypeScript layer and the build

**Files:**
- Create: `crates/ast-js/src/wasm.rs` (`#[cfg(target_arch = "wasm32")] mod wasm;` in `lib.rs`), `js/package.json`, `js/tsconfig.json`, `js/src/index.ts`, `js/.gitignore` (`dist/`, `src/wasm/`, `node_modules/`), `tools/build_js.sh`, `js/test/smoke.test.mjs`
- Modify: `crates/starlink-ast/tests/test_source_headers.rs` (cover `.ts` and `.mjs`)

**Interfaces:**
- Consumes: every function of Tasks 8 to 11.
- Produces: the JavaScript surface of the spec's section 8, exactly: the five classes `FitsChan`, `FitsTable`, `Frame`, `Mapping`, `FrameSet`, their methods and properties with the names, parameter orders, defaults and return shapes written there, and the module functions `fromNative`, `toNative`, `astVersion`, plus the internal `__setErrorClass(ctor: Function)`.
  `js/src/index.ts` exports `default init`, `initSync`, `AstError`, `version`, and re-exports the rest.

Rules for `wasm.rs`, each a decision recorded above:

- Three structs: `Frame { inner: Box<dyn Frame> }`, `Mapping { inner: Box<dyn Mapping> }`, `FrameSet { inner: starlink_ast::frames::FrameSet }`, plus `FitsChan` and `FitsTable` over their library types. Every method takes `&self` or `&mut self`; no parameter is an exported class by value.
- `frame_methods!($ty, $get, $get_mut)` and `mapping_methods!(...)` generate the section 8 methods once each and are invoked for `Frame` and `FrameSet`, `Mapping` and `FrameSet`. The attribute methods of section 4 are a third macro, `attribute_methods!`, invoked for `Frame`, `Mapping`, `FrameSet` and `FitsChan`. On `FrameSet` the attribute target is the FrameSet itself.
- Hidden `__asFrame(&self) -> Frame` on `Frame` and `FrameSet`, and `__asMapping(&self) -> Mapping` on `Mapping` and `FrameSet`, each a deep copy. `fn frame_arg(value: &JsValue) -> Result<Box<dyn Frame>, JsValue>` and `mapping_arg` call the method with `Reflect::get` and `Function::call0` and downcast the result with `TryFromJsValue`; a value without the method is a `TypeError` naming the parameter.
- `fn throw(fault: Fault) -> JsValue`: `Ast` constructs the registered class with `(code.c_name(), code.as_raw(), [message, ...context])`; `Range`, `Type` and `Unsupported` are `js_sys::RangeError`, `TypeError` and `Error`. Every exported method returns `Result<T, JsValue>`.
- `tran`: inputs arrive as a `js_sys::Array` of `Float64Array`; each is copied into one contiguous buffer with `copy_to`, `points::tran` runs, and each output axis is written with `copy_from` into the caller's array or a new `Float64Array`. An element that is not a `Float64Array` is a `TypeError`. The inputs are all copied before any output is written.
- `tranPoint(point: &[f64], forward: Option<bool>, out: Option<Float64Array>)` returns `out` itself when given, else a new plain array.
- `setTableSource`: `struct JsTableSource(js_sys::Function, Rc<RefCell<Option<JsValue>>>)` with `unsafe impl Send` under `#[cfg(target_arch = "wasm32")]` and the comment that wasm32 has one thread so the value never crosses one. `read_table` calls `Function::call3`; a thrown value, a returned thenable (`Reflect::has(value, "then")`) or a value that is not a `FitsTable`, `null` or `undefined` is stored in the shared cell (the last two as a `TypeError`) and `read_table` returns `AstError::new(ErrorCode::Inter, ...)`. A returned `FitsTable` is copied through a hidden `__copy()` method, as the union arguments are. `FitsChan::read` takes the cell's value after the library returns and throws it in place of the library's error.
- TypeScript: `unchecked_param_type` and `unchecked_return_type` on every `JsValue`, and one `typescript_custom_section` declaring `FrameLike`, `MappingLike`, `FrameRef = number | "base" | "current"`, and the result shapes (`{ value: number; nchars: number }` and the others of section 8).
- `get(name)` on a `Frame` needs `&mut self`, as `get_attribute` does.
- No exported method has an integer parameter: an integer a JavaScript caller gives (a FitsChan's `card`, `addColumn`'s dimensions, a row limit) is an `f64` converted by the `whole` module of Task 9.
- Nothing in this file computes: a body is an argument conversion, one call into Tasks 8 to 11 or the library, and a result conversion.

`js/src/index.ts`:

```ts
export class AstError extends Error {
  readonly code: string; readonly status: number; readonly messages: string[];
  constructor(code: string, status: number, messages: string[]);   // message = messages.join("\n"); name = "AstError"
}
export default async function init(input?: InitInput | Promise<InitInput>): Promise<void>;  // wasm init({ module_or_path }), then __setErrorClass(AstError)
export function initSync(bytes: BufferSource | WebAssembly.Module): void;
export const version: string;      // package.json's version, written into src/version.ts by the build
export * from "./wasm/ast_js.js";  // minus the default export and the __ names
```

`js/package.json`: `"name": "starlink-ast"`, `"version": "0.1.0"`, `"type": "module"`, `"license": "LGPL-3.0-or-later"`, `"exports": { ".": { "types": "./dist/index.d.ts", "import": "./dist/index.js" } }`, `"files": ["dist", "README.md"]`, `"engines": { "node": ">=24" }`, the optional TypeScript peer dependency, `devDependencies` of `typescript` only, and `"repository"` with `"directory": "js"`.

`tools/build_js.sh`, on the model of `tools/build_plotter.sh` (rustup's cargo, `unset CC CFLAGS LDFLAGS`, its own `CARGO_TARGET_DIR=target/js/cargo`, fat LTO, one codegen unit, the CLI checked against the workspace pin):
`cargo build -p ast-js --target wasm32-unknown-unknown --release`; `wasm-bindgen --target web --out-dir js/src/wasm`; `wasm-opt -Oz` in place when present, or exit 1 under `--require-wasm-opt`; write `js/src/version.ts`; `npx tsc -p js`; copy `js/src/wasm/*` to `js/dist/wasm/`; print the `.wasm` size and exit 1 above 4.5 MB under `--check-size`; with `--test`, `node --test js/test/`.

- [ ] **Step 1: Write the smoke test** (`js/test/smoke.test.mjs`): a call before `initSync` throws; after it, `astVersion` starts with `"ast "`; `Mapping.zoom(2, 2.5).tran([new Float64Array([1]), new Float64Array([NaN])])` is `[[2.5], [NaN]]`; `new Frame(2).get("Nonsense")` throws something for which `instanceof AstError` holds, `code === "AST__BADAT"`, `messages.length >= 1` and `message === messages.join("\n")`.
- [ ] **Step 2:** Write `wasm.rs`, `index.ts`, `package.json`, `tsconfig.json` (`strict`, `module` and `moduleResolution` `nodenext`, `declaration`, `rootDir: src`, `outDir: dist`) and the script.
- [ ] **Step 3:** Here: `cargo test -p ast-js` and `--test meta`; expected: PASS (the wrappers are not compiled natively).
- [ ] **Step 4 [wasm host]:** `cargo clippy -p ast-js --no-deps --target wasm32-unknown-unknown -- -D warnings`, then `tools/build_js.sh --test`; expected: the smoke test passes. Read `js/dist/wasm/ast_js.d.ts` and confirm no `any` appears in a public signature.
- [ ] **Step 5:** Commit: "Add the wasm-bindgen wrappers, the TypeScript layer and the package build".

### Task 13: The Node tests

**Files:**
- Create: `crates/ast-js/tests/expected_values.rs`, `js/test/expected/*.json`, `js/test/helpers.mjs`, and one `js/test/<topic>.test.mjs` per group below
- Modify: `PLAN.md` §6 (one row per libm relaxation)
- Fixture: an integral-field header, added upstream first

**Interfaces:**
- Consumes: the built package (`js/dist`).
- Produces: `js/test/expected/<fixture>.json`, each `{ "fixture": path, "linear": bool, "ulps": n, "points": { "in": [[hex,...],...], "forward": [[hex,...],...] }, "formatted": [[string,...],...], "native": string, "fits": [card,...] }` with every `f64` as its 16 hex digits.

`expected_values.rs` computes each file from the Rust library through Tasks 8 to 11 and fails when the committed file differs: bit for bit when `linear`, within `ulps` otherwise; `AST_JS_REGENERATE=1` rewrites the files.
`helpers.mjs` holds the one comparator, `assertPoints(actual, expected, ulps)`, which treats `NaN` as equal to `NaN` only, takes `ulps` from the file, and has no default.
A fixture's `ulps` is the measured wasm32-against-native difference, set in the Rust test beside the fixture's name with a comment, and each non-zero one is a named row in `PLAN.md` §6.

The integral-field header (`NAXIS = 2`, `WCSAXES = 3`): no fixture has one, and the fixture tree is mirrored from the C repository.
Write the header and commit it to the fixture tree in the `reference/starlink-ast` submodule on a new branch, `u/timj/ifu-header-fixture`, cut from the submodule's `origin/master` after a fetch; the user opens the upstream pull request from it (authorized 2026-12-15).
Never push, and never touch `../ast`.
Mirror the header into `crates/starlink-ast/tests/fixtures/` with the tree's manifest, and confirm C and the port read it to the same Native text before any Node test uses it.
The mirrored copy lands with this stage; the submodule pin moves only when the upstream pull request has merged, by the sync protocol.

- [ ] **Step 1:** Write `expected_values.rs` and generate the files; run `cargo test -p ast-js`; expected: PASS, and FAIL after hand-editing one hex digit in a file (then restore it).
- [ ] **Step 2: Write the Node tests**, each file named for its group, every case of the spec's section 10 present:
  - `read.test.mjs`: a FITS header read and transformed against expected; the FITS → Native → FITS round trip; an unreadable header's `AstError` code; `warnings()` after a read that raises one and empty after a read that raises none; `cards()`; `putCards` in both forms; the card getters returning `null` for a missing card.
  - `native.test.mjs`: `lsst.ast` through `fromNative`, transformed against expected; `toNative` options; a Region's Native text throwing a plain `Error` that is not an `AstError`.
  - `points.test.mjs`: `NaN` in and out; the PermMap forward and inverse, with and without output arrays; the returned arrays being the ones passed; `tranPoint` with `out` returning `out`; an output array that is also an input; zero-length arrays; count and length mismatches as `RangeError`; a missing direction as `AstError`; the integral-field header transformed and `formatPoint` giving three strings.
  - `frameset.test.mjs`: `findIdent`; `frameAttr` on every Frame with `current` unchanged; `class`, `isA`, `frameIsA`; `setFrameAttr` against the three calls and `current` restored after a throw; `pickAxes` and `mapSplit` on a cube; frame references `0`, `1.5`, `nframe + 1`, `"Base"` as `RangeError`.
  - `attributes.test.mjs`: `has` for a present, an absent and a misspelled name; `IsLatAxis(i)` and `IsLonAxis(i)` over a cube's axes with `has` first, and `get` on the spectral axis throwing `AST__BADAT`; `Zoom` and `LutInterp` by name; `setAttr` with a string, a number and a boolean; `getNumber`, `getBoolean`; `isA` up, across, and throwing `RangeError` for a non-class.
  - `frame.test.mjs`: every Frame and Mapping method that takes or returns a point as `number[]`, called once against expected values, since section 10 lists none of them and each has its own marshaling: `format`, `unformat`, `formatPoint`, `norm`, `distance`, `offset`, `offset2`, `angle`, `axAngle`, `axDistance`, `axOffset`, `resolve`, `intersect`, `rate`, and `convert` and `findFrame` returning a `FrameSet` or `null`; an axis of `0` or `naxes + 1` as `RangeError`; `getFitsK` and `setFitsK` with a value above 2^53.
  - `tables.test.mjs`: a `-TAB` header with tables put up front and through the callback; a callback that throws (`read()` throws that same object, by identity, and the FitsChan then reads with a working callback); a callback that uses the FitsChan being read (likewise usable after); a callback returning a Promise (`TypeError`); every column type round-tripped.
  - `ownership.test.mjs`: every method that takes an object (`addFrame`, `remapFrame`, `Mapping.series`, `Mapping.parallel`, `Frame.compound`, `new FrameSet`, `putTable`, `putTables`, `write`, `convert`, `findFrame`, `toNative`) called, then the argument used and freed without error; `Mapping.series(m, m)`; `copy()` independent of its source; `invert()` changing the object and `simplify()` not.
  - `freed.test.mjs`: `free`, `using`, a method on a freed object throwing, a freed object passed as an argument throwing, and the module still working after each.
- [ ] **Step 3 [wasm host]:** `tools/build_js.sh --test` on Node 24 and on Node 26; expected: all pass. For each libm fixture, measure the largest difference, set `ulps` to it, and regenerate.
- [ ] **Step 4:** Commit: "Test the package in Node against values the Rust library produced".

### Task 14: README, type-checked examples and the readout benchmark

**Files:**
- Create: `js/README.md`, `tools/extract_readme_examples.py`, `js/bench/readout.mjs`, `docs/perf/2026-12-<dd>-js-readout.tsv`
- Modify: `tools/build_js.sh` (`--typecheck`), root `README.md` (a pointer to the package)

The README documents the surface of section 8 and carries, as fenced `ts` blocks, the examples the spec promises: loading (`init` four ways); a header read and a readout with `tranPoint` and `formatPoint`; the cube example that finds sky axes with `has` then `getBoolean`; `mapSplit` first and the PermMap plane-fixing fallback, carried through to the 2-D sky FrameSet; changing a cube's spectral system and unit with `set` (frequency to wavelength in µm); selecting an alternate WCS with `findIdent`; listing the WCS a header offers with `frameAttr`; `-TAB` tables with `setTableSource` and its three rules, and that `TabOK` must be positive; `using`; and the notes the spec requires beside their methods: `isA` and the Frame-is-not-a-Mapping difference, `invert()` on a shared FrameSet with its two alternatives, `getNumber`'s 15 digits, `warnings()` holding the most recent read or write's and needing `ReportLevel` of at least 1 (its default), `FitsTable` having no attributes, the crate version the package was built from.

- [ ] **Step 1:** Write `extract_readme_examples.py`: every `ts` block of `js/README.md` becomes one function in `js/test/readme_examples.ts`, importing from `"../dist/index.js"`; a block that fails to parse as a fenced block is an error, and zero blocks is an error.
- [ ] **Step 2:** Write the README.
- [ ] **Step 3:** `--typecheck` runs the extractor and `npx tsc --noEmit -p js/tsconfig.test.json` over `src/` and the extracted file.
- [ ] **Step 4:** Write `js/bench/readout.mjs`: a FitsChan-read FrameSet, `tranPoint` with `out` then `formatPoint`, a million iterations after warm-up, printing nanoseconds per readout and writing the TSV row (date, machine, Node version, figure).
- [ ] **Step 5 [wasm host]:** `tools/build_js.sh --test --typecheck` with `typescript@6.0` and with `typescript@latest`; run the benchmark and commit its TSV. The comparison with CARTA's Emscripten wrapper on the same machine needs CARTA's build and is the user's to run; record it in the same file when it exists.
- [ ] **Step 6:** Commit: "Document the package and type-check its examples".

### Task 15: CI and release

**Files:**
- Modify: `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `docs/releasing.md`, `PLAN.md`, `CHANGELOG.md`, `CLAUDE.md` (the layout block and the build commands), the spec (status line; any decision above that amends it)

- [ ] **Step 1: CI.** A job `js` beside `plotter-wasm`, with a matrix over Node 24 and 26: checkout, the stable toolchain with `wasm32-unknown-unknown` and clippy, the rust cache, `cargo install wasm-bindgen-cli --version 0.2.130 --locked` (cached), `wasm-opt` from the `binaryen` package, `actions/setup-node`, `npm ci` in `js/` (commit `js/package-lock.json`), `cargo test -p ast-js`, clippy for wasm32, `tools/build_js.sh --require-wasm-opt --check-size --test --typecheck`, then the type check again with `typescript@6.0`. Add `tools/build_plotter.sh --smoke` to the job's Node 24 leg.
- [ ] **Step 2: Release.** In `release.yml` add `"js-v*"` to the tag filter; give the existing `publish` job `if: startsWith(github.ref_name, 'starlink-ast-v')`; add `publish-npm` with `if: startsWith(github.ref_name, 'js-v')`, `needs: ci`, `id-token: write`, which builds with `tools/build_js.sh --require-wasm-opt --test`, checks `"js-v$(jq -r .version js/package.json)" = "$GITHUB_REF_NAME"`, skips when `npm view starlink-ast@$version` succeeds, and runs `npm publish --provenance --access public` in `js/`.
- [ ] **Step 3:** In `docs/releasing.md` add a section "The npm package": the version lives in `js/package.json` alone, the tag is `js-v<version>`, the changelog heading is `## [js <version>]`, the README records the crate version built from, and the first publish and the npm trusted publisher are set up by the user by hand, as the crate's first publish was.
- [ ] **Step 4:** `PLAN.md`: the JavaScript row becomes DONE with what remains (Plot, `fromYaml`, typed properties, Regions, the tables list, the CARTA readout comparison); the spec's status line says built, with this plan's path.
- [ ] **Step 5:** Validate the workflow files (`python3 -c "import yaml,sys; [yaml.safe_load(open(f)) for f in sys.argv[1:]]" .github/workflows/*.yml`), run `--test meta`; expected: PASS. The jobs themselves are verified only when the pull request's CI runs; say so in the pull request description.
- [ ] **Step 6:** Commit: "Build, test and release the npm package in CI".

---

## What needs the user

- **Task 7, step 4:** confirm the NaN protocol decision before it is carried out.
- **Task 13:** open the upstream pull request from the submodule branch `u/timj/ifu-header-fixture` that holds the integral-field header.
- **Stage 4's [wasm host] steps:** run on the Mac, or accept CI as the first verification.
- **Task 15:** the npm account, the trusted publisher, and the first publish.
- **`UseDefs` on a Mapping** reading as its default and refusing a set (the decision table): say if it should be stored instead.
