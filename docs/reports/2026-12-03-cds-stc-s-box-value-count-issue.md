# The Box parser accepts any number of values and splits them in half

Issue text for <https://github.com/cds-astro/cds-stc-rust/>, written 2026-12-03 and filed the same day as <https://github.com/cds-astro/cds-stc-rust/issues/1>.
Found with the `stcs2moc` defect reported in `2026-12-03-cds-moc-visit-box-issue.md`.
Everything below the line is the report.

---

## Summary

`BoxParams::parse` in `src/space/common/region.rs` reads every number after the frame words, two or more, and splits the list at half its length into `pos` and `bsize`.
A Box with the wrong number of values is therefore accepted and silently misassigned: `Box ICRS 10 20 4` parses with a one-value center and a two-value size.

- Version: `stc-s` 0.1.0 (crates.io, 2023-12-12, the only release).
- Still present on `main` as of 2026-12-03.

## Reproducer

`Cargo.toml`:

```toml
[dependencies]
stc-s = "0.1.0"
nom = "7"
```

`src/main.rs`:

```rust
use stc_s::Stc;

fn main() {
    for text in ["Box ICRS 10 20 4 6", "Box ICRS 10 20 4", "Box ICRS 10 20", "Box ICRS 10 20 4 6 8"] {
        let (rest, stc) = Stc::parse::<nom::error::VerboseError<&str>>(text).unwrap();
        println!("{text:?}: rest={rest:?} {:?}", stc.space.unwrap());
    }
}
```

Output, with the parsed `BoxParams` cut out of the `Debug` text:

```
"Box ICRS 10 20 4 6":   rest="" BoxParams { pos: [10.0, 20.0], bsize: [4.0, 6.0] }
"Box ICRS 10 20 4":     rest="" BoxParams { pos: [10.0], bsize: [20.0, 4.0] }
"Box ICRS 10 20":       rest="" BoxParams { pos: [10.0], bsize: [20.0] }
"Box ICRS 10 20 4 6 8": rest="" BoxParams { pos: [10.0, 20.0], bsize: [4.0, 6.0, 8.0] }
```

Only the first is a valid two-dimensional Box.
The other three parse without error and without any remaining input, and `Display` prints them back unchanged, so nothing downstream can tell them from valid input except by counting.
In `moc` 0.19.3 the second and third reach `visit_box` with a one-value center and fail with "Empty ellipse latitude".

## Cause

`src/space/common/region.rs`, `impl RegionParams for BoxParams`:

```rust
  fn parse<'a, E: NomErr<'a>>(input: &'a str) -> IResult<&'a str, Self, E> {
    map(
      many_m_n(2, usize::MAX, preceded(multispace1, double)),
      |pos_and_bsize| {
        let (pos, bsize) = pos_and_bsize.split_at(pos_and_bsize.len() >> 1);
        Self {
          pos: pos.into(),
          bsize: bsize.into(),
        }
      },
    )(input)
  }
```

`len() >> 1` rounds an odd count down, so the extra value lands in `bsize`.
By contrast `CircleParams` takes the last value as the radius with `split_last()` and `EllipseParams` peels the last three, so their centers always get the remaining values; a Box has no fixed-size tail to anchor the split.

## Expected

A Box is a center of `n` values and a size of `n` values, where `n` is the dimensionality of the frame (two for a spherical frame, three for `CART3`), so the count must be even, and `2n` once the flavor is known.
An odd count should be a parse error, or at least the split should leave the surplus in the remaining input rather than in `bsize`.
For comparison, Starlink AST refuses `Box ICRS 10 20 4` with `AST__BADIN`: "Expected another 'bsize' value for a Box, but found '' in an STC-S description".

## Context

Found while checking the Starlink AST `StcsChan` reader (the Rust port of AST) against the CDS crates over a corpus of STC-S documents, where the documents AST rejects for a missing Box size are accepted by `stc-s`.
