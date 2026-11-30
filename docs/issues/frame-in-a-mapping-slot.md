# A bare Frame where a Mapping is expected

## The question

Is a bare Frame in a Mapping slot a side effect of C having made Frame a
Mapping in order to support Region, or is there a real use case for it?

The Rust port refuses one construct C accepts, and the answer decides whether
that is a bug to fix or a faithful narrowing to record.

## Decision

### Revised 2026-11-29

The use case nobody could name on 2026-10-13 exists: a Plot3D built over a Region.
Its side planes hold a CmpFrame of a picked axis of the base Frame and a picked axis of the Region in a Mapping slot, as the dump the C library wrote shows (`crates/starlink-ast/tests/fixtures/plot3d/expected/region_plot.dump`).
`CmpFrame` is therefore the one class added to those that are both Frame and Mapping, alongside `FrameSet` and the Regions.
It transforms as the parallel `CmpMap` of its components, each taken as a Mapping by one rule: a Region, a CmpFrame and a FrameSet (a Plot included) are themselves, so a Region masks points outside itself and a FrameSet applies its Mapping from its base to its current Frame, and any other Frame is a `UnitMap` of its axes.
It follows `cmpframe.c:10145-10286` as the section "What each answer costs" describes, and its `rate` is C's generic numerical `Rate` (`mapping.c`), since neither `frame.c` nor `cmpframe.c` installs one.
A plain Frame in a Mapping slot stays refused.
That refusal is now pinned by `PLAIN_FRAME_IN_MAP_SLOT`, a dump the C library wrote, embedded in `crates/starlink-ast/tests/cmpframe_mapping_oracle/cases.rs`.
`crates/starlink-ast/tests/fixtures/serialisation/frame_in_map_slot.ast` holds a CmpFrame of two plain Frames in a slot, so it now reads and is kept as a control.
The one difference from C in what the port computes is that rule's last clause: where C uses a plain Frame as a Mapping, the port uses the `UnitMap` of its axes that such a Frame transforms as, both as a CmpFrame component and as the Mapping of a split.
The split is where it shows: C's `astPickAxes` on a CmpFrame gives a plain Frame for any single axis, a Region's or a FrameSet's axis included, and C uses that Frame as the Mapping of the split.
Values agree and the dumps differ; `SPLIT_DUMP_EXCLUDED` in `crates/starlink-ast/tests/test_cmpframe_mapping.rs` holds the fifteen oracle cases, with a companion test requiring each dump to equal C's once the plain Frames are rewritten as UnitMaps.

### Decided 2026-10-13 (superseded for CmpFrame)

Decided by the maintainers on 2026-10-13: a Frame does not act as a Mapping in
this port, and the refusal stays.
Nobody could name a real-world use for a bare Frame in a Mapping slot, so C's
acceptance is taken to be a side effect of Frame being a Mapping in C, which
exists to support Region.
Region remains the only Frame that is also a Mapping, and `CmpFrame` gets no
`Mapping` implementation, so `CmpFrame::Simplify` (`cmpframe.c:8963`) has no
counterpart; both statements are superseded for `CmpFrame` by the revision above, which ports `CmpFrame::Simplify` as `CmpFrame::simplified`.
The fixture below stays as the record of what C accepts and this port refuses.

## What is settled, and is not being asked

A Region is a Frame *and* a Mapping in this port
(`crates/starlink-ast/src/regions/mod.rs:93`), so both of these are read, written
and byte-compared today:

| Construct | Components | C | This port |
|---|---|---|---|
| `CmpFrame` holding Frames | Frames | accepted | accepted |
| `CmpFrame` holding a Region | Frames — a Region is a Frame | accepted | accepted; `crates/starlink-ast/tests/fixtures/region_in_cmpframe.ast` |
| `CmpMap` holding a Region | Mappings — a Region is a Mapping | accepted | accepted, 33 fixtures |
| `CmpFrame` holding a general Mapping | — | **rejected** | rejected |
| `CmpMap` holding a bare Frame | Mappings — a bare Frame is a Mapping in C only | accepted | **rejected — the question** |

The Region-in-`CmpFrame` row has no simplify fixture behind it because every
`CmpFrame` in that corpus is a Region's own Frame — the opposite nesting.
The reference product for it is a dump the C library wrote, added alongside the
failing fixture so the refusal below cannot widen to catch it.

`CmpFrame` refusing a general Mapping is not a mirror gap: C refuses it too.
`AstCmpFrame`'s fields are `AstFrame *frame1` and `AstFrame *frame2`
(`cmpframe.h:301-302`) and `astCmpFrame_` calls `astCheckFrame` on both
arguments (`cmpframe.c:10634-10635`). The asymmetry with `CmpMap` is C's, and
the port reproduces it: `CmpFrame` holds two `DynFrame`
(`crates/starlink-ast/src/frames/cmpframe.rs:25-26`), `CmpMap` two `DynMapping`
(`crates/starlink-ast/src/mappings/cmpmap.rs:102-103`).

## Why C accepts it

`Frame::Transform` (`frame.c:11739`) transforms through
`astUnitMap( astGetNaxes( this ) )` (`frame.c:11806`), so a bare Frame used as
a Mapping is an exact copy.
`CmpFrame::Transform` (`cmpframe.c:9898`) relies on that: it builds
`astCmpMap( this->frame1, this->frame2, 0, ... )` at `cmpframe.c:9975` — a
CmpMap whose components are Frames — and wraps it in PermMaps at
`cmpframe.c:9997-10018`.
C's own comment on that function says the result "will normally be a UnitMap
but may not be if the CmpFrame contains any Regions" (`cmpframe.c:9921-9923`),
which is the reading this question tests.

C accommodated the arrangement deliberately, not accidentally: `frame.c:6233`
installs a `DoNotSimplify` override returning zero, so a Frame with `Ident` set
stays simplifiable as a Mapping where the base rule at `mapping.c:1152` would
have blocked it.
The port mirrors that override
(`crates/starlink-ast/src/mappings/mod.rs:674`).

## The artifact

`crates/starlink-ast/tests/fixtures/frame_in_map_slot.ast` is a dump the C library
wrote: a FrameSet whose `Map3` slot holds `Begin CmpFrame`.
`astAddFrame` accepted it, `astTran2` transformed through it, and the Channel
dumped it without error.
`crates/starlink-ast/tests/fixtures/region_in_cmpframe.ast` is the settled nesting
from the same probe, written by the same library run.
Reproduce both with `tools/oracle_fixtures/frame_in_map_slot_probe.c`.

`crates/starlink-ast/tests/test_frame_in_map_slot.rs` pins the refusal and keeps
it narrow.
Its first test reads the FrameSet's `Map<n>` slots structurally, requires one to
hold a Frame class, and requires the read to fail naming that class, so the
test cannot pass because the fixture stopped containing the construct.
Its other two require the 33 Region-in-`CmpMap` nestings and the
Region-in-`CmpFrame` dump to keep reading, so the gap cannot be closed by
refusing Frames in Mapping slots wholesale, nor the refusal widened to catch the
settled cases.

## What each answer costs

**If there is a real use case:** implement `Mapping` for `CmpFrame` — one
class, not seven.
`Transform` follows `cmpframe.c:10145-10286`, taking a Region, a CmpFrame or a FrameSet (a Plot included) component as itself and `UnitMap::new(naxes)` for a plain Frame component; `Simplify` follows `cmpframe.c:9210`.
For a plain Frame the `UnitMap` is the object C's Frame transforms through (`frame.c:11975`), so the values are C's; the dumps differ where C keeps the plain Frame itself as a Mapping, which shows in a split on one axis (the revised decision above).
The downcast that distinguishes a Region is already in the tree (`regions::any_as_region`, `crates/starlink-ast/src/regions/mod.rs:1340`, already applied to a Frame at `crates/starlink-ast/src/regions/data.rs:145`).
One further both-traits class alongside `FrameSet` and the nine Regions sits
inside the existing design; the port design spec's note under "Sibling traits, no hierarchy" and its revision history (rev 45) record it.

**If there is none:** the exclusion stays, and this document records the answer
as its reason.
This was the answer taken on 2026-10-13 for a plain Frame, which stands; for `CmpFrame` the first answer was taken on 2026-11-29.

## Evidence

No fixture in the simplify corpus puts a bare Frame in a Mapping slot, and the
Region case, the one with obvious meaning, already works.
