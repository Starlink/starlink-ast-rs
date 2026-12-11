# Codecov coverage Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A `coverage.yml` workflow that measures `starlink-ast`'s tier-1/2 tests with default and with all features, merges the two, and uploads the report for `crates/starlink-ast/src/` to Codecov as the C library's workflow does.

**Architecture:** `cargo-llvm-cov` runs the tests twice with `--no-report`, then writes one merged lcov file and one HTML report, both filtered to the library's sources; `codecov/codecov-action` uploads the lcov file under the same skip rule as C. The commands are proven locally before the workflow is written.

**Tech Stack:** GitHub Actions, `cargo-llvm-cov` 0.9.x, `llvm-tools-preview`, Codecov.

**Spec:** `docs/superpowers/specs/2026-12-11-codecov-coverage-design.md`

## Global Constraints

- Branch `u/timj/code-scanning`; never push.
- Model: `reference/starlink-ast/.github/workflows/coverage.yaml` and `reference/starlink-ast/codecov.yml`; copy their comments' reasoning where it carries over, rewritten for this repository.
- Workflow-level `permissions: contents: read`.
- Action versions: `actions/checkout@v7`, `dtolnay/rust-toolchain@stable`, `Swatinem/rust-cache@v2.9.1` (as `ci.yml`); `taiki-e/install-action@v2` with `tool: cargo-llvm-cov`; `actions/upload-artifact@v7`; `codecov/codecov-action@v7` (current majors; v7 keeps the `files`, `disable_search`, `fail_ci_if_error`, `verbose`, `token` inputs C uses).
- Stable toolchain only; no doctests.
- Only files under `crates/starlink-ast/src/` in the report.

## Review Focus

- A push to this repository before `CODECOV_TOKEN` exists: the run must pass and skip the upload, not fail on it.
- A pull request from a fork: no secret reaches it, and it must still upload, tokenless, as C's condition allows.
- A newer push to the same branch: the older run is cancelled, except on `main`, where every run completes.
- Files outside `crates/starlink-ast/src/` (test programs, examples, `build.rs`, `audit-tools`, generated files under `target/`) must not reach the report; Step 4's check pins it locally and `codecov.yml` backs it up.
- The second, all-features run must add to the first rather than replace it; Step 4 compares line counts of a feature-gated file between a default-only report and the merged one.

---

### Task 1: Coverage workflow, Codecov configuration and its mention in CLAUDE.md

**Files:**
- Create: `.github/workflows/coverage.yml`
- Create: `codecov.yml`
- Modify: `CLAUDE.md` (the "Repository layout" principle 2 paragraph that says what the CI workflow runs)

- [ ] **Step 1: Install the tool locally**

`rustup component add llvm-tools-preview` for the stable toolchain, then `brew install cargo-llvm-cov`.
Run: `cargo llvm-cov --version`
Expected: `cargo-llvm-cov 0.9.4` (or later 0.9.x).
Check `env | rg '^(RUSTC|CARGO|RUSTDOC)='` prints nothing first; if the conda environment's variables are set, unset them for these commands.

- [ ] **Step 2: Write the report check (the failing test)**

A shell check, kept in the scratchpad (not committed), `check_lcov.sh LCOV`, which fails unless:
- the file exists and has at least one `SF:` line;
- every `SF:` path, relative to the repository root, starts with `crates/starlink-ast/src/`;
- `crates/starlink-ast/src/lib.rs` is among them.
It prints the `SF:` count and the overall `LH`/`LF` totals.

Run it against `target/llvm-cov/lcov.info` before any run.
Expected: FAIL (no file).

- [ ] **Step 3: Run the two passes and an unfiltered report**

```
cargo llvm-cov clean --workspace
cargo llvm-cov --no-report -p starlink-ast
cargo llvm-cov report --lcov --output-path <scratch>/default-only.info
cargo llvm-cov --no-report -p starlink-ast --all-features
cargo llvm-cov report --lcov --output-path <scratch>/unfiltered.info
```

Time each pass (`time`), redirect test output to scratch logs, and read their tails.
Expected: both passes end with every test program `ok`.
Run `check_lcov.sh <scratch>/unfiltered.info`.
Expected: FAIL, listing the paths outside `crates/starlink-ast/src/`; these decide the filter.

- [ ] **Step 4: Write the filter and prove it**

Choose `--ignore-filename-regex` (LLVM regular-expression syntax, no lookahead) to drop exactly the paths Step 3 listed, then:
`cargo llvm-cov report --lcov --output-path target/llvm-cov/lcov.info --ignore-filename-regex '<regex>'`
Run: `check_lcov.sh target/llvm-cov/lcov.info`
Expected: PASS.

Merge check: for one file compiled only with a non-default feature (find one with `rg -l 'cfg\(feature = "(simd-eval|tracing|call-counts)"\)' crates/starlink-ast/src`), its `LH` in the merged report is greater than in `default-only.info`.
Expected: greater.

Also `cargo llvm-cov report --html --output-dir <scratch>/html --ignore-filename-regex '<regex>'` produces `<scratch>/html/html/index.html` or `<scratch>/html/index.html`; note which, for the artifact path.

- [ ] **Step 5: Write `.github/workflows/coverage.yml`**

Name `Coverage`.
Triggers, concurrency and the fork comment as in C's `coverage.yaml`, with `master` read as `main`.
One job `coverage` on `ubuntu-latest`, job-level `env: CODECOV_TOKEN: ${{ secrets.CODECOV_TOKEN }}`, steps in this order: checkout; toolchain with `components: llvm-tools-preview`; rust-cache; install `cargo-llvm-cov`; one step per pass (default, then all features) after a `cargo llvm-cov clean --workspace`; the lcov report and the HTML report with Step 4's regex (keep the regex in one workflow-level `env` variable so both reports use the same one); upload the lcov file (`coverage-lcov`) and the HTML directory (`coverage-html`) with `actions/upload-artifact@v7`; then the Codecov upload, with C's condition copied exactly:

```yaml
if: ${{ env.CODECOV_TOKEN != '' || github.event.pull_request.head.repo.fork }}
```

and `files: target/llvm-cov/lcov.info`, `disable_search: true`, `fail_ci_if_error: true`, `verbose: true`, `token: ${{ secrets.CODECOV_TOKEN }}`.
The coverage file paths must match those Step 4 used.

- [ ] **Step 6: Write `codecov.yml`**

A comment saying the uploaded lcov file is already restricted to `crates/starlink-ast/src/` by the report filter and that this list is defense in depth, then an `ignore:` list naming `crates/starlink-ast/tests`, `crates/starlink-ast/examples`, `crates/starlink-ast/build.rs`, every other directory under `crates/`, `fuzz`, `tools`, `web` and `reference`.

- [ ] **Step 7: Verify the files**

Run: `ruby -ryaml -e 'w = YAML.load_file(".github/workflows/coverage.yml"); p w["permissions"]; p w[true].keys; p w["concurrency"]; c = YAML.load_file("codecov.yml"); p c["ignore"].size'`
Expected: `{"contents"=>"read"}`, `["push", "pull_request", "workflow_dispatch"]` (YAML reads `on:` as `true`), the concurrency hash with `cancel-in-progress` naming `refs/heads/main`, and a non-zero count.
Run: `rg -n 'master' .github/workflows/coverage.yml`
Expected: no output.

- [ ] **Step 8: CLAUDE.md**

After the sentence ending "plus clippy, fmt and docs without it." add one sentence: a separate workflow, `coverage.yml`, measures the same tier-1 / tier-2 tests with the default features and with every feature, and uploads the merged coverage of `crates/starlink-ast/src/` to Codecov.
Keep the paragraph's existing line wrapping style.

- [ ] **Step 9: Commit**

```bash
git add .github/workflows/coverage.yml codecov.yml CLAUDE.md
git commit -m "Measure test coverage and upload it to Codecov"
```

The body records the local wall time of each pass from Step 3 and that the upload is skipped until the `CODECOV_TOKEN` secret exists.
The pre-commit `check yaml` hook must pass.
