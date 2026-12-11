# Design: test coverage reported to Codecov

Date: 2026-12-11.
Branch: `u/timj/code-scanning`, after the code-scanning fixes.
Status: approved 2026-12-11 (a short design; the change is small).

## Intent

The C library reports its test coverage to Codecov on every push and pull request; the port should do the same, so the same question (which library code do the tests reach?) has an answer on both sides.
The C setup is the model: `reference/starlink-ast/.github/workflows/coverage.yaml` and `reference/starlink-ast/codecov.yml`.

## Goals

- A new workflow, `.github/workflows/coverage.yml`, modeled on the C workflow's triggers and upload logic:
  - every push to any branch, every pull request, and `workflow_dispatch`;
  - the job skipped for a pull request whose head branch is in this repository, unlike C: the push run has already measured that branch, and the pull request run measures the merge with `main` but Codecov files it under the head commit, merging two trees whose line numbers differ wherever `main` changed the same files;
  - a concurrency group per workflow and ref that cancels superseded runs except on `main`;
  - one job on `ubuntu-latest`;
  - `CODECOV_TOKEN` read from the repository secret into job-level `env`, and the upload skipped when there is no token unless the run is a pull request from another repository (which uploads tokenless), so a push to a fork, or this repository before the secret exists, runs green without uploading.
    The test for "another repository" compares the head repository's full name with this one, as the Codecov action does, rather than C's `head.repo.fork`, which is also true for a pull request inside a fork, where a tokenless upload fails.
- `cargo-llvm-cov` is pinned to its 0.9 minor release, because its default filename filter is what keeps the unit-test files inside `src/` (`tests.rs`, `*_tests.rs`) out of the report; `codecov.yml` names them too.
- The workflow sets `permissions: contents: read` at its top, so it does not raise a new `actions/missing-workflow-permissions` alert.
- What is measured, as chosen: `starlink-ast`'s own test programs (tiers 1 and 2, `cargo test -p starlink-ast`), run twice, with the default features and with `--all-features`, merged into one report.
  The default run already has `attribute-strings` on, through the crate's dev-dependency on itself; the all-features run adds `simd-eval`, `tracing` and `call-counts`.
- Only `crates/starlink-ast/src/` is reported: the test files, examples, build script and the other workspace crates (`audit-tools` is a dev-dependency) are kept out by the report's filename filter and, as in C, by a `codecov.yml` ignore list as defense in depth.
- The lcov file and an HTML report are uploaded as workflow artifacts, as in C.
- `CLAUDE.md`'s paragraph on what CI runs gains one sentence naming the coverage workflow.

## Non-goals

- The C-ABI shim (`starlink-ast-capi`), which only tier 3 exercises; CI does not run tier 3.
- Doctests: coverage of them needs a nightly toolchain, and the workflow stays on stable like the rest of CI.
- Test-result (JUnit) uploads to Codecov, which C's main test workflow does; a separate change if wanted, since it needs `cargo-nextest`.
- Coverage thresholds, Codecov status-check configuration or a README badge; C configures none of them.

## Approaches

What to measure:

1. Library tests with default features only. Simplest, but the feature-gated code reads as uncovered.
2. **Library tests with default and with all features, merged** (chosen). Counts the feature-gated code; roughly twice the test time.
3. Option 2 plus tier 3 against the C-ABI shim. The only way to measure `starlink-ast-capi`, but needs the submodule and a C build in CI, which CI does not do today.

How to measure (the builder's call, recorded here): `cargo-llvm-cov`, which uses rustc's source-based instrumentation, runs on stable with the `llvm-tools-preview` component, and documents merging several `--no-report` runs into one `report`.
`cargo-tarpaulin` is Linux-only and measures less precisely; `grcov` needs the profile plumbing done by hand.

## Workflow shape

```
cargo llvm-cov clean --workspace
cargo llvm-cov --no-report -p starlink-ast
cargo llvm-cov --no-report -p starlink-ast --all-features
cargo llvm-cov report --lcov --output-path lcov.info  --ignore-filename-regex <everything but crates/starlink-ast/src>
cargo llvm-cov report --html --output-dir coverage-html  (same filter)
```

Toolchain from `dtolnay/rust-toolchain@stable` with `llvm-tools-preview`; `cargo-llvm-cov` from `taiki-e/install-action`; `Swatinem/rust-cache` as in `ci.yml`.
Upload with `codecov/codecov-action` with `files: lcov.info`, `disable_search: true`, `fail_ci_if_error: true`, `verbose: true` and the token, as C does.
Action versions follow what `ci.yml` uses where it uses the same action, and the current major release otherwise.

## Verification

- Run the same commands locally with `cargo-llvm-cov` installed: both runs pass, and `lcov.info` names only files under `crates/starlink-ast/src/`.
- Record the local wall time of the two runs, to set expectations for CI.
- Parse the workflow and `codecov.yml` as YAML; confirm the workflow-level `permissions`.
- The upload itself is proven only on GitHub, once the `CODECOV_TOKEN` secret exists; until then the workflow runs and skips the upload.

## Left to the builder

- The exact `--ignore-filename-regex` (LLVM regular expressions have no lookahead, so it names what to drop rather than what to keep).
- Whether tests that run long under instrumentation need anything; none is expected, since the instrumented build is a debug build like CI's test job.
