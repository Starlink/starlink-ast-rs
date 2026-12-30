# Roman benchmark fixtures

The Mappings of the C library's `perf/bench_transform.c`, as C's own Native dumps, for `ast-bench roman` and `ast-bench engines` (`../../README.md`).
`tools/perf/gen_roman_fixtures.c` holds their construction; regenerate them with

    tools/perf/build_c_engine.sh bench
    target/perf/c/bench/gen_roman_fixtures crates/ast-bench/fixtures/roman
