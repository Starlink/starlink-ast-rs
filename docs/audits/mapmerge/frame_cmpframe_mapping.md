# `Simplify` audit — CmpFrame

C source: reference/starlink-ast/src/cmpframe.c
Rust: crates/starlink-ast/src/frames/cmpframe_mapping.rs
Audited: 2026-11-29 against pin 6691f492
Citations: verified against pin 37f52a20
Extension points: classified

Uncited C steps:
- cmpframe.c:9249 (fn Simplify) — `Local Variables:` is the local-variable declaration block, not a step

`CmpFrame` has no `MapMerge`; C gives it a `Simplify` body
(`cmpframe.c:9256-9296 (fn Simplify)`), which simplifies the two component
Frames and returns a copy holding them when either changed.
`CmpFrame`'s `Mapping::simplified` (`frames/cmpframe_mapping.rs:187-192 (fn simplified)`)
reaches it through the Frame-side `CmpFrame::simplify_frame`
(`frames/cmpframe.rs:1154-1168 (fn simplify_frame)`), which ports the body.

| # | C step | C site | Rust site | extension point | verdict |
|---|---|---|---|---|---|
| 1 | Initialise | cmpframe.c:9256-9257 (fn Simplify) | -- | ceremony | n/a: the Rust returns `AstResult<(DynMapping, bool)>`, so there is no pointer to pre-clear |
| 2 | Check the global error status | cmpframe.c:9259-9260 (fn Simplify) | -- | ceremony | n/a: errors travel in `AstResult`, so there is no ambient status to test on entry |
| 3 | Obtain a pointer to the CmpFrame structure | cmpframe.c:9262-9263 (fn Simplify) | -- | ceremony | n/a: the Rust method already has `&self` |
| 4 | Simplify each of the component Frames | cmpframe.c:9265-9267 (fn Simplify) | frames/cmpframe.rs:1154-1155 (fn simplify_frame) | architecture | ported |
| 5 | Did any usable simplification occur? | cmpframe.c:9269-9272 (fn Simplify) | frames/cmpframe.rs:1156-1158 (fn simplify_frame), frames/cmpframe_mapping.rs:187-189 (fn simplified) | architecture | ported |
| 6 | Make a copy of the supplied CmpFrame | cmpframe.c:9274-9276 (fn Simplify) | frames/cmpframe.rs:1159 (fn simplify_frame) | architecture | ported |
| 7 | Replace the two component Frames with the simplified Frames | cmpframe.c:9278-9282 (fn Simplify) | frames/cmpframe.rs:1160-1167 (fn simplify_frame) | architecture | ported |
| 8 | If no simplication took place, return a clone of the supplied pointer | cmpframe.c:9284-9290 (fn Simplify) | frames/cmpframe_mapping.rs:192 (fn simplified) | architecture | ported |
| 9 | If an error occurred, annul the returned pointer | cmpframe.c:9292-9293 (fn Simplify) | -- | ceremony | n/a: an error is returned through `?`, so there is no result pointer to annul |
| 10 | Return the result | cmpframe.c:9295-9296 (fn Simplify) | frames/cmpframe_mapping.rs:190 (fn simplified) | ceremony | ported |
