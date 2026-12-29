// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! Writing and reading the NATIVE encoding through a YamlChan, against what
//! the C library writes and reads.
//!
//! The oracle is `tests/yamlchan_native_oracle/`, indexed by its `cases.txt`,
//! whose layout the directory's `README.md` describes.
//! Each `write` and `write-read-error` case is an Object, as Native text in
//! `inputs/<name>.native`, and the Full of the YamlChan that writes it; the
//! port must write the lines C wrote, `<name>.yaml`, byte for byte, and leave
//! the Object as it was.
//! Each such document must read back, with YamlEncoding unset, to the Object
//! C read, `<name>.readback.native`, or fail as C failed,
//! `<name>.readback.error`.
//! Each `doc`, `doc-native` and `doc-asdf` case is a document,
//! `docs/<name>.yaml`, which must read, with YamlEncoding unset, NATIVE or
//! ASDF, to the Object C read, fail with C's error code and messages, or give
//! no Object, leave the warnings C left, `docs/<name>.warnings` (no file when
//! there are none), and leave YamlEncoding as C left it,
//! `docs/<name>.encoding`.
//! Each `doc-reads` case is a document read three times through one
//! YamlChan with YamlEncoding unset; each read must give what C's read of the
//! same number gave, `docs/<name>.read<n>.*`, and the last leave YamlEncoding
//! as C left it.
//!
//! Every Native fixture is also written through a YamlChan in the NATIVE
//! encoding and read back, and the Native dump of what is read must be the
//! dump of the Object written, as `ast_tester/testchanroundtrip.c` checks
//! for C.
//!
//! The input of `double-infinite` holds the text `inf`, which a Channel
//! refuses, so its ShiftMap is built here, with the shifts the probe gives it.
//!
//! C ancestor of the oracle: none; it is captured by
//! `tools/oracle_fixtures/yaml_native_probe.c`.

use std::fs;
use std::path::PathBuf;

use starlink_ast::error::AstResult;
use starlink_ast::mappings::ShiftMap;
use starlink_ast::{AnyObject, Channel, KeyMap, YamlChan, YamlEncoding};

use crate::common::native_round_trip::round_trip_native_fixtures;
use crate::common::{c_name, from_native_string, native_dump, test_intra_transforms};

/// The number of `write` and `write-read-error` rows of `cases.txt`.
const WRITE_CASES: usize = 36;

/// The number of `doc`, `doc-native` and `doc-asdf` rows of `cases.txt`.
const DOC_CASES: usize = 38;

/// The number of `doc-reads` rows of `cases.txt`.
const DOC_READS_CASES: usize = 1;

/// The number of reads of a `doc-reads` case.
const DOC_READS: usize = 3;

/// Document cases whose warnings the port does not give as C does, each with
/// the reason; their Object or error and YamlEncoding are still compared.
/// `excluded_document_warnings_still_differ` fails when one matches.
const DOC_WARNINGS_EXCLUDED: &[(&str, &str)] = &[(
    "truncated-in-object",
    "C loads the WinMap as it reads the CmpMap's MapB and warns of the Nin \
     the WinMap left unread before the CmpMap's loader fails; the port \
     reads the whole description before loading it, and reports no unread \
     item after a loader fails (PLAN.md section 5, the order of the errors \
     of a corrupt dump)",
)];

fn oracle_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/yamlchan_native_oracle")
}

/// A `write` or `write-read-error` row of `cases.txt`.
struct WriteCase {
    name: String,
    full: i32,
}

/// The name, kind and Full of each row of `cases.txt`, in order.
fn rows() -> Vec<(String, String, i32)> {
    let text = fs::read_to_string(oracle_dir().join("cases.txt")).expect("cases.txt");
    let mut rows = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields = line.splitn(4, ' ');
        let name = fields.next().expect("a name");
        let kind = fields.next().expect("a kind");
        let full = fields.next().expect("a Full");
        rows.push((
            name.to_string(),
            kind.to_string(),
            full.parse().expect("Full is an integer"),
        ));
    }
    rows
}

/// The `write` and `write-read-error` rows of `cases.txt`, in order.
fn write_cases() -> Vec<WriteCase> {
    rows()
        .into_iter()
        .filter(|(_, kind, _)| kind == "write" || kind == "write-read-error")
        .map(|(name, _, full)| WriteCase { name, full })
        .collect()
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
    chan.config_mut().set_full(full.into());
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

/// What a read gave, in the form of the oracle's files: the Native dump of
/// the Object; for an error, the C name of its code and then each of its
/// messages, one to a line; or an empty string for no Object.
fn outcome(result: AstResult<Option<AnyObject>>) -> String {
    match result {
        Ok(Some(obj)) => native_dump(&obj).expect("a dump"),
        Ok(None) => String::new(),
        Err(err) => {
            let mut text = format!("{}\n{}\n", c_name(err.code()), err.message());
            for line in err.context() {
                text.push_str(line);
                text.push('\n');
            }
            text
        }
    }
}

/// YamlEncoding as the oracle's `.encoding` files give it.
fn encoding_text(chan: &YamlChan) -> &'static str {
    if !chan.test_yaml_encoding() {
        "unset"
    } else {
        match chan.yaml_encoding() {
            YamlEncoding::Asdf => "ASDF",
            YamlEncoding::Native => "NATIVE",
        }
    }
}

/// The file of `dir` that holds what C read for the case `name`, the one of
/// `<name>.<ext>` for the extensions `exts` that exists, and its text.
/// Exactly one of them must exist.
fn c_outcome(dir: &std::path::Path, name: &str, exts: &[&str]) -> (String, String) {
    let found: Vec<&str> = exts
        .iter()
        .copied()
        .filter(|ext| dir.join(format!("{name}.{ext}")).exists())
        .collect();
    let [ext] = found[..] else {
        panic!("{name}: {} files of what C read, {found:?}", found.len());
    };
    let text = fs::read_to_string(dir.join(format!("{name}.{ext}"))).expect("the C outcome");
    (ext.to_string(), text)
}

/// The warnings of `chan` as the oracle's `.warnings` files give them: the
/// value of `Warning_1`, then of `Warning_2`, and so on, each followed by a
/// newline.
fn warning_lines(chan: &YamlChan) -> String {
    let Some(map) = chan.warnings() else {
        return String::new();
    };
    (1..=map.map_size())
        .map(|i| {
            let key = format!("Warning_{i}");
            let text = map
                .get_0c(&key)
                .unwrap_or_else(|e| panic!("{key}: {e}"))
                .unwrap_or_else(|| panic!("{key}: no value"));
            format!("{text}\n")
        })
        .collect()
}

/// Each document C wrote reads back, with YamlEncoding unset, to the Object
/// C read from it, or fails as C failed; and the read leaves YamlEncoding
/// set to NATIVE.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn every_written_document_reads_back_as_c_reads_it() {
    let mut compared = 0;
    let mut failures = Vec::new();
    for case in write_cases() {
        let text = fs::read_to_string(oracle_dir().join(format!("{}.yaml", case.name)))
            .expect("the C document");
        let mut chan = YamlChan::from_string(&text);
        let got = outcome(chan.read());
        let (_, want) = c_outcome(
            &oracle_dir(),
            &case.name,
            &["readback.native", "readback.error"],
        );
        if got != want {
            failures.push(format!("{}:\n--- C\n{want}--- port\n{got}", case.name));
        }
        if encoding_text(&chan) != "NATIVE" {
            failures.push(format!(
                "{}: YamlEncoding is {} after the read",
                case.name,
                encoding_text(&chan)
            ));
        }
        compared += 1;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(compared, WRITE_CASES);
}

/// The YamlChan that reads the document case `name` of the kind `kind`, with
/// YamlEncoding unset, NATIVE or ASDF as the kind says, and what it read;
/// `None` for a row that is not a document case.
fn read_document(name: &str, kind: &str) -> Option<(YamlChan, AstResult<Option<AnyObject>>)> {
    let encoding = match kind {
        "doc" => None,
        "doc-native" => Some(YamlEncoding::Native),
        "doc-asdf" => Some(YamlEncoding::Asdf),
        _ => return None,
    };
    let path = oracle_dir().join(format!("docs/{name}.yaml"));
    let text = fs::read_to_string(path).expect("the document");
    let mut chan = YamlChan::from_string(&text);
    if let Some(encoding) = encoding {
        chan.set_yaml_encoding(encoding);
    }
    let result = chan.read();
    Some((chan, result))
}

/// The warnings C's read of the document case `name` left, from its
/// `.warnings` file; a case with no such file is one whose read left none.
fn c_warnings(name: &str) -> String {
    let path = oracle_dir().join(format!("docs/{name}.warnings"));
    match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => panic!("{}: {e}", path.display()),
    }
}

/// Each document case reads, with YamlEncoding as its kind says, as C read
/// it: the same Object, the same error code and messages, or no Object; with
/// the same warnings; and leaves YamlEncoding as C left it.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn every_document_reads_as_c_reads_it() {
    let dir = oracle_dir().join("docs");
    let mut compared = 0;
    let mut failures = Vec::new();
    for (name, kind, _) in rows() {
        let Some((chan, result)) = read_document(&name, &kind) else {
            continue;
        };
        let got = outcome(result);
        let (_, want) = c_outcome(&dir, &name, &["readback.native", "error", "none"]);
        if got != want {
            failures.push(format!("{name}:\n--- C\n{want}--- port\n{got}"));
        }
        let want_warnings = c_warnings(&name);
        let got_warnings = warning_lines(&chan);
        let excluded = DOC_WARNINGS_EXCLUDED.iter().any(|(n, _)| *n == name);
        if got_warnings != want_warnings && !excluded {
            failures.push(format!(
                "{name}: warnings:\n--- C\n{want_warnings}--- port\n{got_warnings}"
            ));
        }
        check_encoding(&dir, &name, &chan, &mut failures);
        compared += 1;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(compared, DOC_CASES);
}

/// Record in `failures` a difference between YamlEncoding of `chan` and
/// what C left after reading the document case `name`, `<name>.encoding`
/// in `dir`: its text followed by a newline.
fn check_encoding(dir: &std::path::Path, name: &str, chan: &YamlChan, failures: &mut Vec<String>) {
    let want = fs::read_to_string(dir.join(format!("{name}.encoding"))).expect("the encoding");
    let got = format!("{}\n", encoding_text(chan));
    if got != want {
        failures.push(format!(
            "{name}: YamlEncoding:\n--- C\n{want}--- port\n{got}"
        ));
    }
}

/// Each `doc-reads` case gives, at each of its reads through one YamlChan,
/// what C's read of the same number gave: the same Object, the same error
/// code and messages, or no Object, with the same warnings; and the last
/// read leaves YamlEncoding as C left it.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn every_document_stream_reads_as_c_reads_it() {
    let dir = oracle_dir().join("docs");
    let mut compared = 0;
    let mut failures = Vec::new();
    for (name, kind, _) in rows() {
        if kind != "doc-reads" {
            continue;
        }
        let text = fs::read_to_string(dir.join(format!("{name}.yaml"))).expect("the document");
        let mut chan = YamlChan::from_string(&text);
        for n in 1..=DOC_READS {
            let read = format!("{name}.read{n}");
            let got = outcome(chan.read());
            let (_, want) = c_outcome(&dir, &read, &["readback.native", "error", "none"]);
            if got != want {
                failures.push(format!("{read}:\n--- C\n{want}--- port\n{got}"));
            }
            let want_warnings = c_warnings(&read);
            let got_warnings = warning_lines(&chan);
            if got_warnings != want_warnings {
                failures.push(format!(
                    "{read}: warnings:\n--- C\n{want_warnings}--- port\n{got_warnings}"
                ));
            }
        }
        check_encoding(&dir, &name, &chan, &mut failures);
        compared += 1;
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(compared, DOC_READS_CASES);
}

/// Each case of [`DOC_WARNINGS_EXCLUDED`] still leaves warnings other than
/// C's.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn excluded_document_warnings_still_differ() {
    let rows = rows();
    for (name, reason) in DOC_WARNINGS_EXCLUDED {
        assert!(!reason.is_empty(), "{name}: no reason");
        let (_, kind, _) = rows
            .iter()
            .find(|(n, _, _)| n == name)
            .unwrap_or_else(|| panic!("{name}: no row"));
        let (chan, _) =
            read_document(name, kind).unwrap_or_else(|| panic!("{name}: not a document row"));
        assert_ne!(
            warning_lines(&chan),
            c_warnings(name),
            "{name} now leaves C's warnings; remove it from DOC_WARNINGS_EXCLUDED"
        );
    }
}

/// A string that YAML would read as another type if it were not quoted keeps
/// its text through a write and a read in the NATIVE encoding.
#[test]
fn strings_that_look_typed_keep_their_text() -> AstResult<()> {
    let texts = ["1.0", "0x10", "true", "~", " 2 ", ""];
    let mut km = KeyMap::new();
    for (i, text) in texts.iter().enumerate() {
        km.put_0c(&format!("k{i}"), text, None)?;
    }
    let mut chan = YamlChan::with_string_sink();
    chan.set_yaml_encoding(YamlEncoding::Native);
    assert_eq!(chan.write(&AnyObject::KeyMap(Box::new(km)))?, 1);
    let document = chan.into_string();
    let Some(AnyObject::KeyMap(back)) = YamlChan::from_string(&document).read()? else {
        panic!("the document holds a KeyMap:\n{document}");
    };
    for (i, text) in texts.iter().enumerate() {
        assert_eq!(
            back.get_0c(&format!("k{i}"))?.as_deref(),
            Some(*text),
            "entry k{i} of\n{document}"
        );
    }
    Ok(())
}

/// A NATIVE document read with YamlEncoding unset is read as NATIVE and
/// leaves YamlEncoding NATIVE; an ASDF document read with YamlEncoding
/// NATIVE has no Object C can read, as C's capture records.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn encoding_selects_what_is_read() -> AstResult<()> {
    let native = "%YAML 1.1\n%TAG ! tag:starlink.ac.uk:ast/\n---\n\
                  ZoomMap: !ZoomMap\n  Nin: 2\n  IsA: Mapping\n  Zoom: 0.5\n...\n";
    let mut chan = YamlChan::from_string(native);
    assert!(!chan.test_yaml_encoding());
    let Some(AnyObject::ZoomMap(zoom)) = chan.read()? else {
        panic!("the document holds a ZoomMap");
    };
    assert_eq!(zoom.zoom(), 0.5);
    assert!(chan.test_yaml_encoding());
    assert_eq!(chan.yaml_encoding(), YamlEncoding::Native);

    let dir = oracle_dir().join("docs");
    let asdf = fs::read_to_string(dir.join("asdf-document.yaml")).expect("the document");
    let mut chan = YamlChan::from_string(&asdf);
    chan.set_yaml_encoding(YamlEncoding::Native);
    let want = fs::read_to_string(dir.join("asdf-document.error")).expect("C's error");
    assert_eq!(outcome(chan.read()), want);
    assert_eq!(chan.yaml_encoding(), YamlEncoding::Native);
    Ok(())
}

/// The Native fixtures found, the Objects read from them, the files at which
/// the Native Channel stops with an error, and the Objects compared.
const ROUND_TRIP_FILES: usize = 1106;
const ROUND_TRIP_OBJECTS: usize = 1106;
const ROUND_TRIP_UNREAD: usize = 0;

/// Round trips through a YamlChan in the NATIVE encoding known to fail, as
/// `(fixture, reason)`, each reason naming the failure C's round-trip test
/// lists for the same fixture.
/// C's test lists none, so the list is empty and
/// `excluded_round_trips_still_differ` has nothing to check.
const NATIVE_ROUND_TRIP_EXCLUDED: &[(&str, &str)] = &[];

/// Write `obj` through a YamlChan in the NATIVE encoding and read it back
/// through another, as C's round-trip test does.
fn through_yaml(obj: &AnyObject) -> AstResult<Option<AnyObject>> {
    let mut writer = YamlChan::with_string_sink();
    writer.set_yaml_encoding(YamlEncoding::Native);
    assert_eq!(writer.write(obj)?, 1);
    let mut reader = YamlChan::from_string(&writer.into_string());
    reader.set_yaml_encoding(YamlEncoding::Native);
    for t in test_intra_transforms() {
        reader.register_intra(t)?;
    }
    reader.read()
}

/// Every Object of the Native fixtures written through a YamlChan in the
/// NATIVE encoding reads back to an Object with the same Native dump.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn every_native_fixture_round_trips() {
    let result = round_trip_native_fixtures(through_yaml);
    let failures: Vec<String> = result
        .failures
        .iter()
        .filter(|(file, _, _)| !NATIVE_ROUND_TRIP_EXCLUDED.iter().any(|(f, _)| f == file))
        .map(|(file, index, what)| format!("{file}: Object {index}:\n{what}"))
        .collect();
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    let unread: Vec<String> = result
        .unread
        .iter()
        .map(|(file, err)| format!("{file}: {err}"))
        .collect();
    assert_eq!(
        (result.files, result.objects, result.unread.len()),
        (ROUND_TRIP_FILES, ROUND_TRIP_OBJECTS, ROUND_TRIP_UNREAD),
        "unread:\n{}",
        unread.join("\n")
    );
    assert_eq!(result.compared, ROUND_TRIP_OBJECTS);
}

/// Each round trip of [`NATIVE_ROUND_TRIP_EXCLUDED`] still fails.
#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn excluded_round_trips_still_differ() {
    if NATIVE_ROUND_TRIP_EXCLUDED.is_empty() {
        return;
    }
    let result = round_trip_native_fixtures(through_yaml);
    for (file, reason) in NATIVE_ROUND_TRIP_EXCLUDED {
        assert!(
            result.failures.iter().any(|(f, _, _)| f == file),
            "{file} now round-trips; remove it from NATIVE_ROUND_TRIP_EXCLUDED ({reason})"
        );
    }
}
