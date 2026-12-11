# Design: clear the open code-scanning alerts

Date: 2026-12-11.
Branch: `u/timj/code-scanning`, off main.
Status: approved 2026-12-11 (a short design; the change is small).

## Intent

GitHub's default CodeQL setup reports seven open alerts on main at `57feac99`.
The repository's security tab should hold only alerts that need attention, so each is either fixed or shown to be a misreading and removed at its source.

## The alerts

- Alerts 1–4, `actions/missing-workflow-permissions`, on the four jobs of `.github/workflows/ci.yml` (`fixture-mirror`, `build-and-test`, `plotter-wasm`, `package`).
  No job sets `permissions`, so each runs with the repository's default `GITHUB_TOKEN` scope.
  Real: none of the jobs needs more than to read the repository.
- Alerts 5–7, `cpp/wrong-type-format-argument`, at `tools/oracle_fixtures/plot3d_attrs_probe.c` lines 300, 390 and 464.
  False positives.
  Each passes `xxtest( (AstPlot *) p, ... ) ? "true" : "false"` to a `%s`.
  The default setup scans C without a build and without the `reference/starlink-ast` submodule, so `AstPlot` is an unknown type, the cast is misparsed, and the analysis takes the `int` call as the argument.
  The probe compiles cleanly with `-Wall -Wextra -Wformat=2` against the real headers, and these three lines are the only ones in the tree with an `Ast*` cast inside a `? "true" : "false"` printf argument; the many such arguments without a cast are not flagged.

## Goals

- `ci.yml` gets a workflow-level `permissions: contents: read`, covering every job, present and future.
  `release.yml` already calls `ci.yml` with `contents: read`, so the release path keeps working: a called workflow may ask for no more than its caller grants, and this asks for the same.
- In `print_axis_state`, `print_scalar_state` and `print_style_state` of `plot3d_attrs_probe.c`, the cast of the `AstPlot3D *` to `AstPlot *` moves out of the printf into a local, `AstPlot *pp = (AstPlot *) p;`, used by every call in the function that cast `p`.
- The probe's output is unchanged: rebuilt against `reference/starlink-ast/build` as its header comment says, it reproduces the committed `crates/starlink-ast/tests/plot3d_attrs_oracle/cases.rs` byte for byte.

## Non-goals

- Changing how CodeQL is configured (advanced setup, a submodule checkout, a C build, or path exclusions).
- Rewriting other probes that do not trip the query today.
- Dismissing alerts on GitHub; they close when the default setup's next analysis of main no longer finds them.

## Approaches

1. **Move the cast out of the printf** (chosen).
   Removes the construct the build-less scan cannot parse, changes no behavior, and is checked by regenerating the probe's output.
   A future probe written the same way would trip the query again.
2. **Dismiss the three C alerts as false positives on GitHub.**
   No code change, but it is an action on GitHub that only the user takes, and the pattern stays to be flagged again when the lines move.
   Not chosen.
3. **Advanced CodeQL setup that checks out the submodule and builds the C.**
   The most accurate analysis, but a new workflow and CI time spent scanning probes that are only ever run by hand.
   Not chosen.

## Verification

- `actionlint` (if installed) or a YAML parse of `ci.yml`; the pull request's own CI run proves the jobs still run with the reduced token.
- Build the probe as its header describes, run it from `crates/starlink-ast/tests/fixtures`, and `diff` its output against the committed `cases.rs`.
- The alerts closing is confirmed only after merge, by the default setup's analysis of main; the pull request's CodeQL run is the earlier signal.

## Left to the builder

- Whether the local in each function replaces every `(AstPlot *) p` there or only the ones in printf arguments: replace them all, so the function has one spelling.
