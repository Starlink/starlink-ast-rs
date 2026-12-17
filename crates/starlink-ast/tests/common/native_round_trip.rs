// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! The round trip of every Native fixture through another channel, as the C
//! test `ast_tester/testchanroundtrip.c` makes it.
//!
//! Every file below `tests/fixtures/` whose name ends in `.map`, `.simp` or
//! `.ast` is read by a Native Channel, one Object after another, with the
//! IntraMap transformations of the C test programs registered.
//! Each Object read goes through the channel under test, written and read
//! back, and the Native dump of the Object read back must equal the Native
//! dump of the Object first read, byte for byte.
//! An Object the Native Channel cannot read is counted as unread, not as a
//! failure, and reading of its file stops there.

use std::fs;
use std::path::{Path, PathBuf};

use starlink_ast::error::AstResult;
use starlink_ast::{AnyObject, Channel, NativeChannel};

use super::{native_dump, test_intra_transforms};

/// The counts and failures of one round trip over the fixtures.
#[derive(Debug, Default)]
pub struct RoundTrip {
    /// The fixture files found.
    pub files: usize,
    /// The Objects the Native Channel read.
    pub objects: usize,
    /// Each file at which the Native Channel stopped with an error, with
    /// the error.
    pub unread: Vec<(String, String)>,
    /// The Objects that went through the channel under test.
    pub compared: usize,
    /// Each Object whose round trip failed: its file, its index within the
    /// file counting from 1, and what failed.
    pub failures: Vec<(String, usize, String)>,
}

fn fixture_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// Add each fixture below `dir` to `out`, as a path relative to `root`.
fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.expect("a directory entry").path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            walk(root, &path, out);
        } else if [".map", ".simp", ".ast"]
            .iter()
            .any(|s| name.len() > s.len() && name.ends_with(s))
        {
            let rel = path.strip_prefix(root).expect("below the root");
            out.push(rel.to_str().expect("a UTF-8 path").to_string());
        }
    }
}

/// The Native fixtures, as paths relative to `tests/fixtures/`, in byte
/// order as C's `strcmp` sorts them.
pub fn native_fixture_files() -> Vec<String> {
    let root = fixture_root();
    let mut files = Vec::new();
    walk(&root, &root, &mut files);
    files.sort();
    files
}

/// The first line at which the dumps `first` and `through` differ, as the C
/// test prints it.
fn first_difference(first: &str, through: &str) -> String {
    let mut a = first.split_inclusive('\n');
    let mut b = through.split_inclusive('\n');
    let mut line = 1;
    loop {
        match (a.next(), b.next()) {
            (None, None) => return "the dumps are the same".to_string(),
            (x, y) if x == y => line += 1,
            (x, y) => {
                let show = |t: Option<&str>| {
                    t.map_or("<end of dump>".to_string(), |t| {
                        t.trim_end_matches('\n').to_string()
                    })
                };
                return format!(
                    "line {line} first:   {}\nline {line} through: {}",
                    show(x),
                    show(y)
                );
            }
        }
    }
}

/// Round-trip every Native fixture through `through`, which writes an
/// Object and reads it back.
pub fn round_trip_native_fixtures(
    through: impl Fn(&AnyObject) -> AstResult<Option<AnyObject>>,
) -> RoundTrip {
    let root = fixture_root();
    let mut result = RoundTrip::default();
    for file in native_fixture_files() {
        result.files += 1;
        let text = fs::read_to_string(root.join(&file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let mut chan = NativeChannel::from_string(&text);
        for t in test_intra_transforms() {
            chan.register_intra(t).expect("a registration");
        }
        for index in 1.. {
            let obj = match chan.read() {
                Ok(Some(obj)) => obj,
                Ok(None) => break,
                Err(err) => {
                    result.unread.push((file.clone(), err.to_string()));
                    break;
                }
            };
            result.objects += 1;
            let first = native_dump(&obj).unwrap_or_else(|e| panic!("{file}: {e}"));
            result.compared += 1;
            let failure = match through(&obj) {
                Err(err) => Some(format!("the round trip failed: {err}")),
                Ok(None) => Some("the round trip read no Object".to_string()),
                Ok(Some(back)) => match native_dump(&back) {
                    Err(err) => Some(format!("the dump failed: {err}")),
                    Ok(dump) if dump == first => None,
                    Ok(dump) => Some(first_difference(&first, &dump)),
                },
            };
            if let Some(failure) = failure {
                result.failures.push((file.clone(), index, failure));
            }
        }
    }
    result
}
