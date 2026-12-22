// Copyright 2026 Association of Universities for Research in Astronomy (AURA)
// SPDX-License-Identifier: LGPL-3.0-or-later

//! No ASDF document, however damaged, makes a YamlChan read panic,
//! overflow its stack or run without end.
//!
//! No C ancestor: the C library is not run here.
//! Every document of the YAML corpus (`tests/fixtures/yaml/`) and of the
//! reader-branch captures (`tests/yamlchan_read_oracle/reader_branches/`) is
//! damaged in ways drawn from a generator seeded with a pass's seed, the
//! document's name and the mutation's index: a byte deleted, duplicated or
//! replaced, two lines swapped, a line duplicated, or the document cut short.
//! Each damaged document is read through a default YamlChan, and the read
//! must return, with an Object or an error.
//!
//! There are two passes:
//!
//! - `mutated_documents_never_panic` gives each document
//!   `MUTATIONS_PER_DOCUMENT` mutations, read from memory: the bytes are
//!   made text with `String::from_utf8_lossy`, so bytes that are not UTF-8
//!   reach the reader as replacement characters.
//! - `mutated_files_never_panic` gives each document
//!   `FILE_MUTATIONS_PER_DOCUMENT` mutations of its own seed, written to a
//!   file and read through a [`FileSource`], so the reader takes the bytes
//!   as a file gives them: a line that is not UTF-8 with U+FFFD in place of
//!   each sequence that is not. The test reports how many cases held bytes
//!   that are not UTF-8 and how many of those read to an Object, and fails
//!   if such a file reads to an Object other than the one its bytes give
//!   decoded as a whole and read from memory, so that a file cut short at
//!   such a line cannot pass. The C library's YAML parser refuses those
//!   bytes, where the port reads them replaced (PLAN.md section 6).
//!
//! The reads of each document run on a thread with a stack of
//! `READ_STACK` bytes, small enough that deep recursion overflows it.
//! A stack overflow aborts the whole test program; before each read the
//! case is written to `yamlchan_mutation_case_<pass>.txt` in the test's
//! temporary directory, so the file names the case that aborted.
//! A read that takes longer than `READ_BUDGET` fails the test, its document
//! saved beside that file; the thread reading it is abandoned.
//! Setting `YAMLCHAN_MUTATION_CASE=<document>:<index>` reads that one case in
//! each pass, and fails a pass in which no document has that name.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use starlink_ast::{Channel, FileSource, YamlChan};

/// The seed the mutations read from memory are drawn from.
const SEED: u64 = 0x5eed_a5df_0000_0008;

/// The seed the mutations read from a file are drawn from.
const FILE_SEED: u64 = 0x5eed_a5df_f11e_0008;

/// How many mutations each document gets when read from memory.
const MUTATIONS_PER_DOCUMENT: usize = 200;

/// How many mutations each document gets when read from a file.
const FILE_MUTATIONS_PER_DOCUMENT: usize = 20;

/// The stack of the thread that reads, in bytes.
const READ_STACK: usize = 1 << 20;

/// The longest one read may take before the test fails.
const READ_BUDGET: Duration = Duration::from_secs(10);

/// Bytes that mean something to a YAML parser or an ASDF reader, which a
/// replacement draws from half the time.
const SPECIAL: &[u8] = b":-[]{},&*!#|>'\"%@` \t\n\r.0123456789eE+";

/// A SplitMix64 generator.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A value below `n`, which must not be zero.
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// The FNV-1a hash of `name`, which makes each document's mutations its own.
fn name_hash(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// One way of damaging a document.
#[derive(Debug, Clone)]
enum Mutation {
    DeleteByte(usize),
    DuplicateByte(usize),
    ReplaceByte(usize, u8),
    SwapLines(usize, usize),
    DuplicateLine(usize),
    Truncate(usize),
}

/// The byte offsets at which the lines of `doc` start, and its length.
fn line_starts(doc: &[u8]) -> Vec<usize> {
    let mut starts = vec![0];
    starts.extend(
        doc.iter()
            .enumerate()
            .filter(|(i, b)| **b == b'\n' && i + 1 < doc.len())
            .map(|(i, _)| i + 1),
    );
    starts.push(doc.len());
    starts
}

impl Mutation {
    /// The mutation `index` of the document `name`, `doc`, drawn with `seed`.
    fn draw(seed: u64, name: &str, index: usize, doc: &[u8]) -> Mutation {
        let mut rng = Rng::new(seed ^ name_hash(name) ^ (index as u64).wrapping_mul(0x9e37));
        let len = doc.len().max(1);
        let nlines = line_starts(doc).len() - 1;
        match rng.below(6) {
            0 => Mutation::DeleteByte(rng.below(len)),
            1 => Mutation::DuplicateByte(rng.below(len)),
            2 => {
                let at = rng.below(len);
                let byte = if rng.below(2) == 0 {
                    SPECIAL[rng.below(SPECIAL.len())]
                } else {
                    (rng.next() & 0xff) as u8
                };
                Mutation::ReplaceByte(at, byte)
            }
            3 if nlines > 1 => Mutation::SwapLines(rng.below(nlines), rng.below(nlines)),
            4 if nlines > 0 => Mutation::DuplicateLine(rng.below(nlines)),
            _ => Mutation::Truncate(rng.below(len)),
        }
    }

    /// `doc` damaged by this mutation.
    fn apply(&self, doc: &[u8]) -> Vec<u8> {
        let mut out = doc.to_vec();
        match *self {
            Mutation::DeleteByte(at) if at < out.len() => {
                out.remove(at);
            }
            Mutation::DuplicateByte(at) if at < out.len() => out.insert(at, out[at]),
            Mutation::ReplaceByte(at, byte) if at < out.len() => out[at] = byte,
            Mutation::SwapLines(a, b) => {
                let starts = line_starts(doc);
                let mut lines: Vec<&[u8]> = starts.windows(2).map(|w| &doc[w[0]..w[1]]).collect();
                lines.swap(a, b);
                out = lines.concat();
            }
            Mutation::DuplicateLine(i) => {
                let starts = line_starts(doc);
                out.splice(starts[i]..starts[i], doc[starts[i]..starts[i + 1]].to_vec());
            }
            Mutation::Truncate(len) => out.truncate(len),
            _ => {}
        }
        out
    }
}

/// Every document mutated, by the name a failure gives it and its path.
fn documents() -> Vec<(String, PathBuf)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut docs = Vec::new();
    for (prefix, dir) in [
        ("yaml/", root.join("fixtures/yaml")),
        ("yaml/rejected/", root.join("fixtures/yaml/rejected")),
        (
            "reader_branches/",
            root.join("yamlchan_read_oracle/reader_branches"),
        ),
    ] {
        let mut here: Vec<(String, PathBuf)> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .map(|e| e.expect("an entry").path())
            .filter(|p| p.extension().is_some_and(|e| e == "asdf"))
            .map(|p| {
                let stem = p.file_stem().unwrap().to_string_lossy().into_owned();
                (format!("{prefix}{stem}"), p)
            })
            .collect();
        here.sort();
        docs.extend(here);
    }
    docs
}

/// The directory the case files, the files read and slow cases are kept in.
fn case_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
}

/// Where a document is read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pass {
    Memory,
    File,
}

impl Pass {
    fn seed(self) -> u64 {
        match self {
            Pass::Memory => SEED,
            Pass::File => FILE_SEED,
        }
    }

    fn per_document(self) -> usize {
        match self {
            Pass::Memory => MUTATIONS_PER_DOCUMENT,
            Pass::File => FILE_MUTATIONS_PER_DOCUMENT,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Pass::Memory => "memory",
            Pass::File => "file",
        }
    }

    fn case_file(self) -> PathBuf {
        case_dir().join(format!("yamlchan_mutation_case_{}.txt", self.label()))
    }
}

/// What one read did.
enum Outcome {
    /// An Object; for a file that is not UTF-8, whether it is the Object
    /// the same bytes give when decoded as a whole and read from memory.
    Object(Option<bool>),
    Null,
    Err,
    Panic(String),
}

/// Read `doc` through a default YamlChan, from memory or from the file
/// `path`, to which it is first written.
fn read(doc: &[u8], pass: Pass, path: &Path) -> Outcome {
    let result = catch_unwind(AssertUnwindSafe(|| match pass {
        Pass::Memory => YamlChan::from_string(&String::from_utf8_lossy(doc)).read(),
        Pass::File => {
            std::fs::write(path, doc).expect("the file read");
            let mut chan = YamlChan::new();
            chan.set_source(Box::new(FileSource::open(path).expect("the file read")));
            chan.read()
        }
    }));
    match result {
        Ok(Ok(Some(obj))) => Outcome::Object(
            (pass == Pass::File && std::str::from_utf8(doc).is_err()).then(|| {
                let whole = YamlChan::from_string(&String::from_utf8_lossy(doc)).read();
                matches!(whole, Ok(Some(w)) if w.to_native_string().ok() == obj.to_native_string().ok())
            }),
        ),
        Ok(Ok(None)) => Outcome::Null,
        Ok(Err(_)) => Outcome::Err,
        Err(payload) => Outcome::Panic(
            payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default(),
        ),
    }
}

/// Whether `doc` holds a byte that is not UTF-8 before the line `...` that
/// ends its YAML, or holds one and has no such line.
fn invalid_before_end(doc: &[u8]) -> bool {
    let bad = match std::str::from_utf8(doc) {
        Ok(_) => return false,
        Err(e) => e.valid_up_to(),
    };
    let starts = line_starts(doc);
    let end = starts.windows(2).find_map(|w| {
        let line = &doc[w[0]..w[1]];
        let line = line.strip_suffix(b"\n").unwrap_or(line);
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        (line == b"...").then_some(w[0])
    });
    end.is_none_or(|end| bad < end)
}

/// What a worker thread reports to the test.
enum Report {
    /// The read of a case is starting.
    Start(usize),
    /// The read of a case returned.
    Done(usize, Outcome, Duration),
    /// Every case of the document has been read.
    Finished,
}

/// The case `YAMLCHAN_MUTATION_CASE` names, if it is set.
fn only_case() -> Option<(String, usize)> {
    std::env::var("YAMLCHAN_MUTATION_CASE").ok().map(|only| {
        let (doc, index) = only.rsplit_once(':').expect("<document>:<index>");
        (doc.to_string(), index.parse().expect("an index"))
    })
}

/// The cases of the document `name` to read in `pass`: every index, or the
/// one `YAMLCHAN_MUTATION_CASE` names.
fn cases_for(name: &str, pass: Pass) -> Option<Vec<usize>> {
    match only_case() {
        Some((doc, index)) => (doc == name).then(|| vec![index]),
        None => Some((0..pass.per_document()).collect()),
    }
}

/// What a pass found.
#[derive(Default)]
struct Summary {
    documents: usize,
    objects: usize,
    nulls: usize,
    errors: usize,
    /// Cases holding bytes that are not UTF-8: all, those read to an
    /// Object, and those read to an Object although such a byte comes
    /// before the end of the YAML, with up to five of the last.
    invalid: usize,
    invalid_objects: usize,
    invalid_early_objects: usize,
    early_examples: Vec<String>,
    /// Up to five cases holding bytes that are not UTF-8 read to an Object.
    invalid_object_examples: Vec<String>,
    slowest: Option<(Duration, String)>,
    problems: Vec<String>,
}

impl Summary {
    fn reads(&self) -> usize {
        self.objects + self.nulls + self.errors
    }
}

/// Read every mutation of every document in `pass`.
fn run_pass(pass: Pass) -> Summary {
    let seed = pass.seed();
    let mut sum = Summary::default();
    for (name, path) in documents() {
        let Some(cases) = cases_for(&name, pass) else {
            continue;
        };
        sum.documents += 1;
        let doc = std::fs::read(&path).expect("the document");
        // The passes run at once and each removes its file, so each has its own.
        let file = case_dir().join(format!(
            "yamlchan_mutation_{}_{}.asdf",
            pass.label(),
            name.replace('/', "_")
        ));
        let (tx, rx) = mpsc::channel();
        let worker_doc = doc.clone();
        let worker_name = name.clone();
        let worker_file = file.clone();
        std::thread::Builder::new()
            .name(format!("mutate {} {name}", pass.label()))
            .stack_size(READ_STACK)
            .spawn(move || {
                for index in cases {
                    let mutation = Mutation::draw(seed, &worker_name, index, &worker_doc);
                    let mutated = mutation.apply(&worker_doc);
                    std::fs::write(
                        pass.case_file(),
                        format!(
                            "seed {seed:#x} document {worker_name} case {index}: {mutation:?}\n"
                        ),
                    )
                    .expect("the case file");
                    if tx.send(Report::Start(index)).is_err() {
                        return;
                    }
                    let t = Instant::now();
                    let outcome = read(&mutated, pass, &worker_file);
                    if tx.send(Report::Done(index, outcome, t.elapsed())).is_err() {
                        return;
                    }
                }
                let _ = tx.send(Report::Finished);
            })
            .expect("a reading thread");
        let mut current = None;
        loop {
            match rx.recv_timeout(READ_BUDGET) {
                Ok(Report::Start(index)) => current = Some(index),
                Ok(Report::Done(index, outcome, elapsed)) => {
                    current = None;
                    let mutation = Mutation::draw(seed, &name, index, &doc);
                    let mutated = mutation.apply(&doc);
                    let case = format!("seed {seed:#x} document {name} case {index}: {mutation:?}");
                    let invalid = std::str::from_utf8(&mutated).is_err();
                    sum.invalid += usize::from(invalid);
                    match outcome {
                        Outcome::Object(whole) => {
                            sum.objects += 1;
                            if whole == Some(false) {
                                sum.problems.push(format!(
                                    "{case}: read to an Object other than the one the whole \
                                     document gives"
                                ));
                            }
                            if invalid {
                                sum.invalid_objects += 1;
                                if sum.invalid_object_examples.len() < 5 {
                                    sum.invalid_object_examples.push(case.clone());
                                }
                                if invalid_before_end(&mutated) {
                                    sum.invalid_early_objects += 1;
                                    if sum.early_examples.len() < 5 {
                                        sum.early_examples.push(case.clone());
                                    }
                                }
                            }
                        }
                        Outcome::Null => sum.nulls += 1,
                        Outcome::Err => sum.errors += 1,
                        Outcome::Panic(msg) => {
                            sum.problems.push(format!("{case}: panicked: {msg}"));
                        }
                    }
                    if sum.slowest.as_ref().is_none_or(|(d, _)| elapsed > *d) {
                        sum.slowest = Some((elapsed, case));
                    }
                }
                Ok(Report::Finished) => break,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let index = current.unwrap_or(usize::MAX);
                    let mutation = Mutation::draw(seed, &name, index, &doc);
                    let saved = case_dir().join(format!(
                        "yamlchan_mutation_slow_{}_{index}.asdf",
                        name.replace('/', "_")
                    ));
                    let _ = std::fs::write(&saved, mutation.apply(&doc));
                    sum.problems.push(format!(
                        "seed {seed:#x} document {name} case {index}: {mutation:?}: \
                         still reading after {READ_BUDGET:?}; saved as {}",
                        saved.display()
                    ));
                    break;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    sum.problems
                        .push(format!("document {name}: the reading thread died"));
                    break;
                }
            }
        }
        let _ = std::fs::remove_file(&file);
    }
    sum
}

/// Run `pass`, print what it found and check it.
fn check_pass(pass: Pass) {
    let started = Instant::now();
    let sum = run_pass(pass);
    let (time, case) = sum.slowest.clone().unwrap_or_default();
    eprintln!(
        "{} pass: {} documents, {} reads: {} Object, {} NULL, {} Err; {} not UTF-8, of \
         which {} read to an Object {:?}, {} with such a byte before the end of the YAML \
         {:?}; slowest {time:?} ({case}); {:?} in all",
        pass.label(),
        sum.documents,
        sum.reads(),
        sum.objects,
        sum.nulls,
        sum.errors,
        sum.invalid,
        sum.invalid_objects,
        sum.invalid_object_examples,
        sum.invalid_early_objects,
        sum.early_examples,
        started.elapsed()
    );
    assert!(sum.problems.is_empty(), "{}", sum.problems.join("\n"));
    if only_case().is_some() {
        assert_eq!(
            sum.reads(),
            1,
            "YAMLCHAN_MUTATION_CASE names no document of the {} pass",
            pass.label()
        );
    } else {
        assert!(
            sum.documents >= 200,
            "only {} documents found",
            sum.documents
        );
        assert_eq!(sum.reads(), sum.documents * pass.per_document());
    }
}

#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn mutated_documents_never_panic() {
    check_pass(Pass::Memory);
}

#[test]
#[cfg_attr(ast_dist_tier = "cutdown", ignore = "fixture not distributed")]
fn mutated_files_never_panic() {
    check_pass(Pass::File);
}
