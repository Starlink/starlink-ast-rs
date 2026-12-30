# ast-bench

Transform benchmarks for the AST port.

Performance work has two eras, and this crate serves both.
While the port is being brought to parity, it times Rust and the reference C library on the same Mappings and the same points.
Once Rust is known to be performant, C is left behind and the gate becomes "this change is not slower than its base", Rust against Rust.
The C engine is therefore optional (the `c-oracle` feature); everything else builds and runs without the `reference/starlink-ast` submodule.

The design is `docs/superpowers/specs/2026-10-15-transform-benchmarking-design.md`.

Whenever the Rust engine runs, it also times `rust-cols`: the same transform called the way a C caller of `astTranN` calls it, with one input array per axis and one output array per axis, and any conversion the port needs inside the timing.
`rust-cols` against `c` is what a C program would see on switching libraries; tables show it in the `cols ns/pt` column.
`run --nan` and `sweep --nan` also time `rust-nan`: the port through the NaN protocol (`transform_nan_protocol`) with its BAD↔NaN boundary passes inside the timing and its buffers allocated once, which is what an entry point using the protocol would cost; tables show it in the `nan ns/pt` column.
It is opt-in because `compare` reports a timing missing from the base as unmatched, and a baseline cannot be saved with it.
`run --npoints 1,4096,1000000` times at the counts given instead of the default 1, 10, 100, 100 000 and 1 000 000; a baseline cannot be saved with it either, since `compare` times the default counts.

## Sets

A set is a file in `sets/` naming oracle sections, one per line with the reason it is there.
`bench` holds one plain Mapping of each class, then the real-world FrameSets and Mappings in the core fixtures (the LSST FrameSets, `brad`, `rigby` and others), so the performance gate covers the objects users transform.
`framesets` holds real-world FrameSets that must stay at parity with C (LSST, TNX, SIP, DSS, TAN) and the worst ratios the first full sweep found (spectral headers, parallel CmpMaps, IntraMaps).
`native` holds every `bench` transform that reaches the code ported from ERFA, PAL or wcslib, and the real-world FrameSets in `wcsconv/inputs`; it measures that code against the C library it replaced.
Every case in a set must have a row that is good on both engines, since the small point counts time only such rows; a test checks this.

## Fairness rules

- Both engines at `-O3` (Rust: the release profile).
- C built with `-ffp-contract=off`, because Rust fuses a multiply and an add only where the code asks for it.
  Both engines ask for it in the sines, cosines and arctangents of SphMap, and the port in those of WcsMap and SlaMap too.
- No explicit SIMD; auto-vectorization is allowed on both sides.
- Every timed case is covered by an asserting oracle gate.

## Known bias

Runs of 100 000 and 1 000 000 points repeat the 24 oracle rows in order.
Real data is less regular, so branch prediction does better here than it would in an application.
The bias applies equally to every engine and every build, so comparisons stay fair; absolute times are slightly optimistic.

## Checking for slowdowns

    ast-bench run --set bench --save      # this machine's baseline
    ast-bench compare --set bench         # after a change

Baselines live under `target/perf/baselines/`, one TSV per set beside the fingerprint (CPU, OS, rustc, C build, profile) of the run that saved it; `compare` refuses a baseline from another fingerprint and says which field differs.
A timing in the baseline or the new run but not both is an error, as is a re-timing that fails.
A timing counts as slower when its fastest sample is more than 10% slower than the baseline's (`SLOWDOWN_THRESHOLD`); a suspect is timed twice more and reported only if every re-timing is slow too, which clears the noise that sub-nanosecond, memory-bound timings show between runs.

To compare with another commit instead of a saved baseline:

    ast-bench compare --set bench --base main

This builds `ast-bench` at that commit in a git worktree under `target/perf/base/<sha>`, into that worktree's own `target` directory, times the set with that build and the current one in three alternating rounds, and compares the combined timings, so both builds see the same machine state.
The base must contain `ast-bench`.
A base older than the `rust-cols` timing has no `rust-cols` rows, which `compare --base` reports as unmatched, so choose a base that has them.
Either build failing a case, or timing a case the other does not, is an error.
The worktree and its build are kept for the next comparison; `git worktree remove target/perf/base/<sha>` removes both.

A report names what got slower, not why.
Changing one Mapping's code can move another's hot loop in the binary: making ZoomMap slower on purpose also made PolyMap's forward transform 20% slower in the same build, although PolyMap does not use ZoomMap.
That slowdown is real for that binary, so `compare` is right to report it, but read a report that lists unrelated classes with this in mind.

## Checking that the NaN path is not the slower one

    ast-bench nan-paths [--set <name> | --set-file <path>]

times `transform_into`, on points whose bad values are `BAD_VALUE`, against `transform_into_nan`, on the same points with NaN in their place, and fails on a case whose NaN path is more than 10% slower.
The NaN path is for callers whose data never holds `BAD_VALUE`, and makes no test that the other does not, so it should never cost more.
Each transform is timed with 1, 100 and 65 536 points, and with 65 536 of which half, scattered at random, are bad: a kernel that branches on a bad point mispredicts there, which good points alone do not show.
A suspect is timed again, with the two paths' points changing places in memory, and reported only if it is slow every time.
On a busy machine a cheap transform can still be reported by chance: it is slower only if it is reported in every run.
`timemap_taiutc.map`, with half its points bad, is slower in some builds and not in others, since both paths branch on a bad point and where the code is placed decides how well that is predicted (`docs/issues/nan-native-mappings.md`).
Without a set it times the whole sweep corpus on one thread; split the corpus into set files to run several at once, and time what those report once more alone.

## Checking that results did not change

    ast-bench bits [--base <git-ref>]

prints a hash of the output bits of every transform in the sweep corpus, through `transform` and through the NaN protocol, at 10 000 points per case.
It fails on any case where the two paths give different bits, since the NaN protocol must not change a result.
With `--base`, it builds `ast-bench` at that commit, runs the same command there, and fails on any case whose hashes differ, including a case that fails to load or transform on one side only.
Use it for changes that must not alter any result, such as a change of data layout.
The hashes depend on the platform's libm, so they are only ever compared on one machine, never committed.

## Measuring how far results moved

    ast-bench ulps --base <git-ref> [--max N]

is for a change that is allowed to move results, such as a vectorized math kernel.
It builds `ast-bench` at the base as `bits --base` does, runs `ast-bench values` there and here (every output value of every corpus case at its oracle rows), and prints one line per case and output axis whose values differ: how many differ and by at most how many ULP, the largest first.
A change of sign, a NaN, or a value becoming or ceasing to be `AST__BAD` prints as a sign/NaN/BAD change.
With `--max N`, each line over N ULP is an error.
A case that loads or transforms on one side only, or gives a different number of values, is an error, since its values cannot be compared.
A base from before the `values` command existed is measured with this tree's `ast-bench`, built against the base's library in the base's worktree and run there, so it reads this tree's `fixtures/` and the base's `starlink-ast` test fixtures.
The worktree is put back as the base has it afterwards.
That needs this tree's `ast-bench` to compile against the base's `starlink-ast`.

## Timing the AVX-512 loops

    tools/perf/time_avx512.sh

runs on an x86-64 machine that has AVX-512, which neither CI nor macOS offers.
SphMap, WcsMap and SlaMap's FK4 conversions have loops built for AVX-512 and for AVX2, chosen at run time.
The script first runs the tests that the builds of each loop give the same bits, and stops if the CPU cannot run the AVX-512 ones.
It then builds `ast-bench` as usual and with `--cfg ast_no_avx512` in `RUSTFLAGS`, which leaves the AVX-512 loops unused, times the `native` set with the two in three alternating rounds, and prints the time per point with AVX-512 and the gain over AVX2.
The transforms in the set that have no such loop, such as those of SpecMap and TimeMap, show how much of a difference is noise: from 0.98 to 1.05 on a shared batch machine.
The timings and the table are left in `target/perf/avx512/`.

## A yardstick for vectorized SphMap

    ast-bench vforce [--max-n N] [--reps R]     # macOS, needs --features vforce

times SphMap both ways on `ast-bench roman`'s inputs through the port and through Apple's vForce (`vvatan2`, `vvsqrt`, `vvsincos`), and reports how far vForce's results are from the port's.
vForce is array-only and macOS-only, so the port does not use it; the timings show how fast a vectorized `eraC2s` and `eraS2c` can be on the machine.
The command is behind a feature because with Accelerate linked into `ast-bench`, every `rust-cols` timing at N=1 took about 11 ns longer, which `compare` reported as a slowdown of every Mapping.

## Records and the full sweep

    ast-bench snapshot --set bench        # needs --features c-oracle

times the set on both engines and writes `docs/perf/<date>-<os>-<arch>-<set>.tsv` with a header naming the commit, machine, compilers and C build.
The records are kept so that each round of optimization can be shown against the ones before it; `docs/perf/README.md` lists them.
`compare --set S --engine both` also prints a warning for each Rust/C ratio more than the slowdown threshold worse than in the newest record of `S` for this platform.
The warning never sets the exit status, since the ratio moves with the machine as well as the code.

    ast-bench sweep                       # needs --features c-oracle

times every section of the three core transform oracles and the bench oracle at 100 and 100 000 points on both engines, writes the rows to `target/perf/sweep-<date>.tsv`, and prints the 20 worst Rust/C ratios and the sections that could not be timed, with the reason for each.
It is meant to be run overnight.

## The Roman benchmark

    ast-bench roman [--engine rust|c|both] [--only name[,name...]] [--max-n N] [--reps R] [--markdown] [-o file.csv]

repeats the C library's `perf/bench_transform.c`, which times the transforms that dominate the Roman Space Telescope's WCS: SphMap both ways, PolyMaps of degree 1, 2 and 5, a degree-3 ChebyMap, the iterative inverses of the degree-2 PolyMap and the ChebyMap, a diagonal and a full 2x2 MatrixMap, a full 3x3 one, and a series of a MatrixMap, the degree-5 PolyMap and a MatrixMap.
The Mappings are that program's, written by `tools/perf/gen_roman_fixtures.c` into `fixtures/roman`; the inputs are its `drand48` values from seed 42, reproduced bit for bit; the point counts run from 1 to 4088x4088, the full Roman WFI science area.
The timing is also the C program's rather than `measure`'s: each point count runs a batch of calls that doubles until it takes at least 20 ms, times that batch `R` times (default 5) and keeps the median time per call, so the numbers are comparable with that program's.
`--only` times the named transforms alone, such as `--only cheby3_fwd,cheby3_inv`.
Both engines get the same buffer, one axis after another, as `astTranP` callers hold them.
With both engines it prints the summary in millions of points per second, the Rust/C speed ratio, and how many output values differ between the engines at the largest point count, in units in the last place.
`-o` writes the C program's CSV (`transform,n_points,rep,time_s`), with the engine appended to each transform's name.
The engine defaults to `both` with the `c-oracle` feature and `rust` without; the largest point count needs more than 1 GB of memory, and `--max-n` limits the sweep.

Regenerate the fixtures from the reference library:

    tools/perf/build_c_engine.sh bench
    target/perf/c/bench/gen_roman_fixtures crates/ast-bench/fixtures/roman

## The same transforms in Rust, C and JavaScript

    ast-bench engines [--engine rust|c|both] [--only name[,name...]] [--sides S,S,...] [--reps R] [--values <dir>]
    node js/bench/engines.mjs [--only name,...] [--sides S,...] [--reps R] [--package dir] [--engine name] [--values dir]

time the cases of `engines.txt`, which are whole images and single Mappings, through the port's two paths, the C library, and the npm package.
An image's simplified Mapping from pixels to sky is timed, both ways, over a square grid of `S` by `S` positions, as in the C library's `perf/bench_frameset.c`; the time to read the image and make that Mapping is given too.
Each prints a line for each batch: the case, the direction, the points in a call, the engine and the seconds per call.
The package's times include copying the points into WebAssembly's memory and out again, which the `unit` case shows alone.
The C library here is built with the options of its own release build, by `tools/perf/build_c_engine.sh release`, and not with those of the other commands, since the aim is to compare what people run.

    tools/perf/compare_engines.py time -o times.tsv
    tools/perf/compare_engines.py tables times.tsv
    tools/perf/compare_engines.py figure times.tsv figure.svg
    tools/perf/compare_engines.py values

runs the two programs in turn five times, prints the medians as Markdown tables, draws the two cameras' speeds, and compares the coordinates the engines give; its header says what to build first.
`docs/reports/2026-12-29-performance-rust-c-javascript.md` is made from it.

## Where C's single-point time goes

    tools/perf/build_c_engine.sh bench
    target/perf/c/bench/prof_tran crates/ast-bench/fixtures unitmap_2d.map all

`prof_tran` (`tools/perf/prof_tran.c`) repeats one operation on a fixture's Mapping for two seconds (a fourth argument changes that) and prints its mean cost in nanoseconds.
`tran` is a one-point forward `astTranN`, the call the `c` engine times.
`pointset`, `malloc` and `transform` are its parts: the two PointSets `astTranN` creates around the caller's arrays and deletes again, the two pointer arrays it allocates and frees, and the protected `astTransform` on PointSets built once, which is the Mapping's arithmetic.
`getnin` and `getnin_p` compare a public attribute read, handle lookup included, with the protected one, and `loop` is the empty loop the other modes include.
`all` runs every mode in turn.
`tools/perf/build_c_engine.sh nothreads` builds the same library with `AST_WITH_PTHREADS=OFF` and the harness against it as `target/perf/c/nothreads/prof_tran`; the difference between the two `tran` lines is what thread safety costs per call.

To see where the cycles go inside one mode, run it for longer and sample it.
On macOS:

    target/perf/c/bench/prof_tran crates/ast-bench/fixtures unitmap_2d.map tran 20 &
    sample prof_tran 5 1 -file target/perf/sample-unitmap.txt

On Linux, `perf record -g` on the same command, then `perf report --no-children`.
The "Sort by top of stack" section at the end of `sample`'s report is the self time per function.
Read it by grouping `pthread_getspecific` and `pthread_once`, which every `astOK` and `astGET_GLOBALS` costs in a thread-safe build; the `pthread_mutex_*` calls and `ManageLock`, the mutex each Object carries; the malloc library; and the `ast*` object functions.
`docs/perf/2026-10-26-macos-aarch64-c-fixed-cost.txt` is one such reading.

## Where the port's time goes

To see where the cycles go in one Rust transform, profile `ast-bench run` on a set file holding just that case.
One case at one point count runs for under a second, too short to sample, so name the case ten times; each copy is timed again, which keeps one process busy for several seconds.
On macOS:

    cargo build --release -p ast-bench
    yes 'framesets wcsconv/inputs/dss.ast' | head -10 > target/perf/profile.txt
    target/release/ast-bench run --set-file target/perf/profile.txt --npoints 100000 > /dev/null &
    sample ast-bench 5 1 -file target/perf/sample-dss.txt

On Linux, `perf record -g` on the same `ast-bench` command, then `perf report --no-children`.
`--npoints` picks the point count to profile; without it the five seconds of sampling mix all five default counts.
At 100 000 points the report is the kernels, here the TPN (polynomial gnomonic) projection, `pal::dcc2s`, `pal::dcs2c` and `atan2`; at 1 point it is the cost of each call, mostly the allocator.
Each copy times the forward and inverse transforms as both `rust` and `rust-cols`, so the profile covers all four.
The release profile keeps symbol names, so `sample` names each function, but a function the compiler inlined is charged to its caller.
The names are in Rust's v0 mangling, which spells the module path as length-prefixed pieces: `12starlink_ast6wcslib3prj12kernel_slice` is `starlink_ast::wcslib::prj::kernel_slice`.
