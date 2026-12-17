// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Writing the NATIVE encoding through a YamlChan, against what the C library
//! writes.
//!
//! The oracle is `tests/yamlchan_native_oracle/`, indexed by its `cases.txt`,
//! whose layout the directory's `README.md` describes.
//! Each `write` and `write-read-error` case is an Object, as Native text in
//! `inputs/<name>.native`, and the Full of the YamlChan that writes it; the
//! port must write the lines C wrote, `<name>.yaml`, byte for byte, and leave
//! the Object as it was.
//!
//! The input of `double-infinite` holds the text `inf`, which a Channel
//! refuses, so its ShiftMap is built here, with the shifts the probe gives it.
//!
//! C ancestor of the oracle: none; it is captured by
//! `tools/oracle_fixtures/yaml_native_probe.c`.

use std::fs;
use std::path::PathBuf;

use starlink_ast::mappings::ShiftMap;
use starlink_ast::{AnyObject, Channel, YamlChan, YamlEncoding};

use crate::common::{from_native_string, native_dump};

/// The number of `write` and `write-read-error` rows of `cases.txt`.
const WRITE_CASES: usize = 35;

fn oracle_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/yamlchan_native_oracle")
}

/// A `write` or `write-read-error` row of `cases.txt`.
struct WriteCase {
    name: String,
    full: i32,
}

/// The `write` and `write-read-error` rows of `cases.txt`, in order.
fn write_cases() -> Vec<WriteCase> {
    let text = fs::read_to_string(oracle_dir().join("cases.txt")).expect("cases.txt");
    let mut cases = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.splitn(4, ' ');
        let name = fields.next().expect("a name");
        let kind = fields.next().expect("a kind");
        let full = fields.next().expect("a Full");
        if kind == "write" || kind == "write-read-error" {
            cases.push(WriteCase {
                name: name.to_string(),
                full: full.parse().expect("Full is an integer"),
            });
        }
    }
    cases
}

/// The Object of the case `name`.
fn input(name: &str) -> AnyObject {
    if name == "double-infinite" {
        // The probe's ShiftMap, as its Native dump in the input file shows.
        let shift = ShiftMap::new([f64::INFINITY, f64::NEG_INFINITY]).expect("a ShiftMap");
        let obj = AnyObject::ShiftMap(shift);
        let file = fs::read_to_string(oracle_dir().join("inputs/double-infinite.native"))
            .expect("the input");
        assert_eq!(
            native_dump(&obj).expect("a dump"),
            file,
            "the ShiftMap built for double-infinite is not the probe's"
        );
        return obj;
    }
    let path = oracle_dir().join(format!("inputs/{name}.native"));
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    from_native_string(&text).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// What a YamlChan in the NATIVE encoding with Full `full` writes for `obj`.
fn write_native(obj: &AnyObject, full: i32) -> String {
    let mut chan = YamlChan::with_string_sink();
    chan.set_yaml_encoding(YamlEncoding::Native);
    chan.config_mut().set_full(full);
    assert_eq!(chan.write(obj).expect("the write"), 1);
    chan.into_string()
}

/// Every Object of the oracle is written as C writes it, byte for byte.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn every_object_writes_as_c_writes() {
    let mut compared = 0;
    let mut failures = Vec::new();
    for case in write_cases() {
        let obj = input(&case.name);
        let got = write_native(&obj, case.full);
        let want = fs::read_to_string(oracle_dir().join(format!("{}.yaml", case.name)))
            .expect("the C document");
        if got != want {
            failures.push(format!("{}:\n--- C\n{want}--- port\n{got}", case.name));
        }
        compared += 1;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(compared, WRITE_CASES);
}

/// A write leaves the Object as it was: its Native dump is the same after
/// the write as before.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn written_objects_are_unchanged() {
    let mut compared = 0;
    for case in write_cases() {
        let obj = input(&case.name);
        let before = native_dump(&obj).expect("a dump");
        let first = write_native(&obj, case.full);
        assert_eq!(native_dump(&obj).expect("a dump"), before, "{}", case.name);
        assert_eq!(write_native(&obj, case.full), first, "{}", case.name);
        compared += 1;
    }
    assert_eq!(compared, WRITE_CASES);
}
