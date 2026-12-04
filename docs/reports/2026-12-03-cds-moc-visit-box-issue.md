# `stcs2moc` refuses every STC-S Box: `visit_box` reads the first `bsize` value for both sizes

Issue text for <https://github.com/cds-astro/cds-moc-rust/>, written 2026-12-03 and filed the same day as <https://github.com/cds-astro/cds-moc-rust/issues/19>.
The defect is the one recorded in the section "A defect in the CDS `moc` crate" of `2026-12-02-stcschan-c-defects.md`; this file is the same finding in the form of a bug report.
Everything below the line is the report; the `stc-s` parser point it refers to is in `2026-12-03-cds-stc-s-box-value-count-issue.md`.

---

## Summary

`moc::deser::stcs::stcs2moc` returns an error for every STC-S `Box`, because `visit_box` in `src/deser/stcs.rs` takes the first `bsize` value for the semi-major axis, for the semi-minor axis and for the position angle.
With `a_deg == b_deg` the check `a <= b` then always fails.

- Version: `moc` 0.19.3 (crates.io, 2026-10-13, the newest release), `stc-s` 0.1.0.
- Still present on `main` as of 2026-12-03 (`src/deser/stcs.rs`, `visit_box`).
- Platform: Linux x86_64, Rust 2024 edition; nothing platform-specific is involved.

## Reproducer

`Cargo.toml`:

```toml
[dependencies]
moc = "0.19.3"
```

`src/main.rs`:

```rust
use moc::deser::stcs::stcs2moc;
use moc::moc::range::RangeMOC;
use moc::qty::Hpx;

fn main() {
    for text in [
        "Box ICRS 10 20 4 6",
        "Box ICRS 10 20 6 4",
        "Box ICRS 10 20 4 4",
        "Circle ICRS 10 20 4",
        "Polygon ICRS 8 17 12 17 12 23 8 23",
    ] {
        let r: Result<RangeMOC<u64, Hpx<u64>>, _> = stcs2moc(10, Some(2), text);
        match r {
            Ok(m) => println!("'{text}' -> MOC with {} cells at order 10", m.n_depth_max_cells()),
            Err(e) => println!("'{text}' -> Err: {e}"),
        }
    }
}
```

Output:

```
'Box ICRS 10 20 4 6' -> Err: Custom error: "Box semi-minor axis out of bounds. Expected: ]0, 4[. Actual: 4."
'Box ICRS 10 20 6 4' -> Err: Custom error: "Box semi-minor axis out of bounds. Expected: ]0, 6[. Actual: 6."
'Box ICRS 10 20 4 4' -> Err: Custom error: "Box semi-minor axis out of bounds. Expected: ]0, 4[. Actual: 4."
'Circle ICRS 10 20 4' -> MOC with 15621 cells at order 10
'Polygon ICRS 8 17 12 17 12 23 8 23' -> MOC with 7113 cells at order 10
```

The reported "Actual" semi-minor value is always the first `bsize` value, whatever the second one is, and the Circle and Polygon controls show the rest of the pipeline is fine.

## Cause

`src/deser/stcs.rs`, `visit_box` (lines 189-195 in 0.19.3):

```rust
    let mut a_deg = skybox.bsize().first().ok_or_else(|| Stc2MocError::Custom {
      msg: String::from("Empty bsize on latitude"),
    })?;
    let mut b_deg = skybox.bsize().first().ok_or_else(|| Stc2MocError::Custom {
      msg: String::from("Empty bsize on longitude"),
    })?;
    let mut pa_deg = skybox.bsize().first().copied().unwrap_or(90.0);
```

All three read `bsize()[0]`.
Since `a_deg == b_deg`, the check at line 213,

```rust
    } else if b <= 0.0 || a <= b {
```

refuses every Box with "Box semi-minor axis out of bounds".
The position angle is also taken from the first size, so even with the sizes fixed a `Box ICRS 10 20 4 6` would get a position angle of 4 degrees.

## Expected

An STC-S Box has a center and two sizes (`bsize`, one along each axis of the frame) and no position angle; `BoxParams` in `stc-s` 0.1.0 holds exactly `center` and `bsize`.
`stcs2moc` should build the coverage of that box: the second `bsize` value for the second size, the two sizes mapped to the semi-axes that `box_coverage` takes, and a position angle fixed by the frame axes (0 or 90 degrees according to which size is the larger, which the existing swap at lines 196-199 already arranges once `pa_deg` starts from a constant).

## Also in `visit_box`: the two center messages name an ellipse

Lines 183-188 report a missing center value as "Empty ellipse longitude" and "Empty ellipse latitude".
They are the messages of `visit_ellipse` (lines 127 and 133) and should say "box".
They are reachable: the `stc-s` 0.1.0 Box parser accepts any two or more values and splits them in half, so `Box ICRS 10 20 4` arrives as `center = [10]`, `bsize = [20, 4]` and `stcs2moc` reports "Empty ellipse latitude" for a Box (that parser behavior is reported separately to `cds-stc-rust`).

## Context

Found while checking the Starlink AST `StcsChan` reader (the Rust port of AST) against `stcs2moc` over a corpus of STC-S documents, where every document with a Box was refused and the Circle, Ellipse, Polygon, Union, Intersection and Not documents were not.
AST reads the same `Box ICRS 10 20 4 6` to a Box region centered on (10, 20) with sides of 4 and 6 degrees.
