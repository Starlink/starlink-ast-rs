# Code-scanning alerts Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Clear the seven open CodeQL alerts on main: four missing workflow permissions in `ci.yml` and three printf false positives in `plot3d_attrs_probe.c`.

**Architecture:** One workflow-level `permissions` block in `ci.yml`; in the probe, the `AstPlot3D *` to `AstPlot *` cast moves out of the printf arguments into one local per function, so the build-less C scan never sees a cast to an unknown type inside a ternary.

**Tech Stack:** GitHub Actions YAML, C (built against `reference/starlink-ast/build`).

**Spec:** `docs/superpowers/specs/2026-12-11-code-scanning-alerts-design.md`

## Global Constraints

- Branch `u/timj/code-scanning`; never push.
- `ci.yml` asks for exactly `contents: read`, the same as `release.yml` grants its `ci` call.
- The probe's output must not change by a byte.

## Review Focus

- `release.yml` calling `ci.yml`: a called workflow asking for more than the caller grants fails at start-up; `contents: read` asks for the same, checked in Task 1 by reading both files.
- A probe built against a reference library older than the pin can differ from the committed `cases.rs` for reasons unrelated to this change; Task 2 compares the old source with the new against the same library, so only the edit is measured.
- `print_axis_state` and friends after the edit must still cast nothing else to `AstPlot *` from `p`; Task 2's grep pins it.

---

### Task 1: Workflow-level token permissions in `ci.yml`

**Files:**
- Modify: `.github/workflows/ci.yml` (between the `env:` block and `jobs:`, lines 10–13)

- [ ] **Step 1: Add the block**

Between `env:` and `jobs:` add, with a two-line comment saying that every job only reads the repository and that `release.yml` grants its `ci` call the same:

```yaml
permissions:
  contents: read
```

- [ ] **Step 2: Verify it parses and says what it should**

Run: `ruby -ryaml -e 'w = YAML.load_file(".github/workflows/ci.yml"); p w["permissions"]; p w["jobs"].values.map { |j| j["permissions"] }.compact'`
Expected: `{"contents"=>"read"}` then `[]` (no job overrides it).

Run: `rg -n -A2 'uses: ./.github/workflows/ci.yml' .github/workflows/release.yml`
Expected: the `ci` job's `permissions: contents: read`.

- [ ] **Step 3: Commit**

```bash
git add .github/workflows/ci.yml
git commit -m "Limit the CI workflow's token to reading the repository"
```

The pre-commit `check yaml` hook must pass.

### Task 2: Move the `AstPlot *` cast out of the probe's printf arguments

**Files:**
- Modify: `tools/oracle_fixtures/plot3d_attrs_probe.c` — `print_axis_state` (292–316), `print_scalar_state` (384–400), `print_style_state` (456–478)

- [ ] **Step 1: Build the unmodified probe and capture its output (the baseline)**

In `reference/starlink-ast/build`, build `tools/oracle_fixtures/plot3d_attrs_probe.c` with the `cc` line from the file's header comment, but with `-o /private/tmp/claude-501/s/142762608864/scratchpad/probe_before`.
Run it from `crates/starlink-ast/tests/fixtures` with stdout to `/private/tmp/claude-501/s/142762608864/scratchpad/before.rs`.
Expected: exit 0, a non-empty file.

- [ ] **Step 2: Edit the three functions**

In each, declare `AstPlot *pp = (AstPlot *) p;` with the function's other locals and replace every `(AstPlot *) p` in the function body with `pp`.
Leave the `(AstPlot *) p` casts at lines 657–660 (outside these functions, and not in printf arguments) alone.

- [ ] **Step 3: Check no cast is left in the three functions**

Run: `rg -n '\(AstPlot \*\) p\b' tools/oracle_fixtures/plot3d_attrs_probe.c`
Expected: only the three `pp` declarations and lines near 657–660.

- [ ] **Step 4: Build the modified probe with warnings on**

Same command as Step 1 plus `-Wall -Wextra -Wformat=2`, output `.../scratchpad/probe_after`.
Expected: exit 0, no warnings.

- [ ] **Step 5: Compare outputs**

Run `probe_after` as in Step 1 to `.../scratchpad/after.rs`, then:
`cmp before.rs after.rs` — expected: no output, exit 0.
Also `diff -q after.rs crates/starlink-ast/tests/plot3d_attrs_oracle/cases.rs` — report the result; a difference here comes from the reference build's age, not from this edit, and is not a failure.

- [ ] **Step 6: Commit**

```bash
git add tools/oracle_fixtures/plot3d_attrs_probe.c
git commit -m "Keep casts to AstPlot out of the Plot3D probe's printf arguments"
```

The commit message body says why: the default CodeQL setup scans C without the submodule's headers, misreads the cast, and reported three false `cpp/wrong-type-format-argument` alerts.
