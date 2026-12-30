# Releasing a crate or the npm package

The published crates are `starlink-ast` and `starlink-ast-egui`, which draws its plots with egui, and, once it exists, `starlink-ast-capi`.
Each crate is versioned on its own, and each release is one commit on `main` and one tag, `<crate>-v<version>`, for example `starlink-ast-v0.1.0`.
A crate's first release has extra steps, because crates.io Trusted Publishing cannot create a crate and there is no published version to compare against; they are in [The first release of a crate](#the-first-release-of-a-crate) below.
The npm package `starlink-ast`, built from `js/`, is released on its own, as [The npm package](#the-npm-package) describes.
Each of them has its own changelog, assembled from the news fragments that came with the changes ([news-fragments.md](news-fragments.md)).
The steps below name `starlink-ast`; for another crate, put its name in the commands and the tag.

## Every release

1. Assemble the crate's news fragments, with the version that step 2 decides:

   ```shell
   tools/news.sh preview starlink-ast <version>   # print the notes, change nothing
   tools/news.sh build starlink-ast <version>
   ```

   This puts a `## [<version>] - <today>` section, with its link, at the top of `crates/starlink-ast/CHANGELOG.md`, and removes the fragments.
   Then edit the section as prose, as the C library's release notes are edited, for a reader who is upgrading from the last published version:

   - Begin with a short paragraph on what the release is about.
   - Keep the headings and their order, and put the most important entries first under each.
   - Merge the entries that concern the same thing, with a nested list where there are several faults, and let the last one decide where they disagree.
   - Leave out the history of the release's own development, such as a fix to a class that the last version did not have, and a speed measured against anything but the last version.
   - Say what a user sees, what was wrong and by how much, in one to three sentences, without pull request numbers, commits or the names of internal functions.

   The section becomes the notes of the GitHub release as it stands; `tools/release_notes.py crates/starlink-ast/CHANGELOG.md <version>` prints them.

2. Decide the version with `cargo-semver-checks`, which compares the public API against the last version published on crates.io:

   ```shell
   cargo install cargo-semver-checks --locked   # once
   cargo semver-checks check-release -p starlink-ast
   ```

   It lists every breaking change it finds and the bump it requires.
   A reported break is either a bug to fix or the reason `y` rises in `0.y.z`; it is never silenced.
   It only vetoes: a bump larger than it requires passes, and it never chooses the number.
   It does not compare the types of a function's arguments and result, so a method that starts to return an `AstResult`, say, passes unreported: each such change needs a `breaking` news fragment when it is made.
3. Set `version` in the crate's `Cargo.toml`; that field is the only place the version is recorded, and the release workflow refuses a tag that does not match it.
   Between releases the field holds the last published version, with no pre-release suffix: the size of the bump is decided by step 2 from what actually changed, so it cannot be chosen in advance.
   `Cargo.lock` records the version too and changes on the next cargo run.
   For `starlink-ast`, also change the crate version `js/README.md` records ("at crate version ... when this release was made"): `tools/build_js.sh` fails when it is not the crate's, so CI's `js` job fails until it is.
   When `y` rises, also change the `starlink-ast = "0.y"` that `crates/starlink-ast/README.md` and the guide's Cargo chapter, `src/guide/cargo.md`, tell the reader to write; `documents_name_the_version_of_this_crate` in `tests/test_guide.rs` fails until they agree.
   `starlink-ast-egui` has to follow, since `starlink-ast`'s types are in its interface: change the version that its `Cargo.toml` and `README.md` ask for, raise its own `y`, and release it after `starlink-ast`, which it needs on crates.io.
   So does a new breaking release of egui, which `cargo-semver-checks` may not report.
4. Build the archive in isolation, which is what docs.rs and every user will build:

   ```shell
   cargo package -p starlink-ast
   ```

   `cargo package` builds the unpacked archive to check that it compiles, but runs no tests.
   The archive carries the subset of `tests/fixtures/` that `tests/fixtures/DIST_MANIFEST` names, as the C library's default `make dist` does: enough to show that a build works, without the corpora that exist to catch library defects.
   `cargo test --features attribute-strings` from the unpacked archive reports the tests that need the rest as ignored; CI's `package` job runs exactly that on every pull request, and `tests/test_dist_manifest.rs` fails if the manifest and the `include` list in `Cargo.toml` differ.
   To run it by hand, unpack `target/package/starlink-ast-<version>.crate` somewhere outside the repository and run that command there; the feature has to be named because the repository's tests reach it through a dev-dependency of the crate on itself, which the archive drops.

5. Run the full suite in the repository checkout, `cargo test -p starlink-ast --no-fail-fast`, and the tier 3 and 4 checks when the submodule is present.
   The checkout has the fixture corpora the archive leaves out, so this covers more than step 4.
6. Commit the changes of steps 1 and 3, the crate's `CHANGELOG.md`, its `newsfragments/`, `Cargo.toml` and `README.md`, the guide's Cargo chapter, `Cargo.lock` and `js/README.md`, as `starlink-ast: release <version>`.
   Merge it to `main`, tag the commit that lands on `main` (a squash or merge commit is fine) as `starlink-ast-v<version>`, and push the tag:

   ```shell
   git checkout main && git pull
   git tag starlink-ast-v<version>
   git push origin starlink-ast-v<version>
   ```

7. Pushing the tag runs `.github/workflows/release.yml`, which runs the CI workflow on the tagged commit and, if it passes, publishes the crate.
   It authenticates with crates.io Trusted Publishing, exchanging a GitHub OIDC token for a short-lived publish token, so no crates.io token is stored in the repository.
   It refuses a tag whose version differs from the crate's `Cargo.toml` or is not in its changelog, and publishes nothing if that version is already on crates.io, so a failed run can be run again.
8. The workflow then creates the GitHub release from the tag, with the version's changelog section as its notes.
   It leaves a release that already exists as it is, so to correct the notes, edit the release on GitHub.
   Only a release of `starlink-ast` is marked as the repository's latest.

After the first release, add the `cargo-semver-checks` GitHub Action to CI so every pull request is checked against the latest published version rather than only at release time.

## The first release of a crate

Trusted Publishing cannot create a crate, so the first version is published by hand from the release commit, and the tag is pushed only after that, so that the workflow finds the version already on crates.io.
There is also nothing for `cargo-semver-checks` to compare against, so step 2 above is skipped.

Before the release commit:

1. Check the crate's `Cargo.toml`.
   `cargo publish` needs `description` and `license`, and docs.rs and the crates.io page use `repository`, `documentation`, `readme`, `keywords` and `categories`; the workspace supplies `license` and `repository`.
   `publish = false`, which the crates that are not published carry, must be absent.
   An `include` list says what the archive carries; `cargo package -p <crate> --list` shows the result.
2. Teach the workflows and the release tools about the crate.
   `.github/workflows/release.yml` takes the crate's name from the tag, so its tag filter alone needs the new crate; the `package` job of `.github/workflows/ci.yml` builds the archives it names.
   `tools/news.sh` lists the packages, and `COVERAGE_IGNORE` in `.github/workflows/coverage.yml` the crates that are not measured.
3. Give the crate a `CHANGELOG.md` and a `newsfragments/` directory, with its `README.md` and its link to `tools/changelog_template.md`, like those of `starlink-ast`, and a fragment that says what the crate is.

The release:

4. Follow steps 1 and 3 to 6 of [Every release](#every-release), stopping before the tag is pushed: the release commit is on `main`, tagged locally or not yet at all.
5. On crates.io, verify your email address under Account Settings, Profile; publishing is refused without one.
6. Under Account Settings, API Tokens, create a token with only the `publish-new` scope, restricted to the crate name, with a short expiry.
7. From the release commit on `main`, run

   ```shell
   CARGO_REGISTRY_TOKEN=<token> cargo publish -p <crate> --locked
   ```

8. On the crate's page, open Settings, Trusted Publishing, and add a GitHub publisher with owner `Starlink`, repository `starlink-ast-rs` and workflow `release.yml`, leaving the environment blank.
   The publisher is tied to the repository's owner and name, so a transfer or rename must be followed by updating it.
   Every crate is configured separately.
9. Revoke the token.
10. Add owners on the crate's Settings page as soon as the crate exists, so nothing depends on one account.
    A GitHub team owner (`github:Starlink:<team>`) lets every member publish and yank, but team owners cannot add or remove owners or change Trusted Publishing, so at least one other person must be a user owner as well.
    A user owner must have logged into crates.io once and accepts an invitation; adding a team requires being a member of it and crates.io having the `read:org` GitHub scope.
11. Tag the release commit `<crate>-v<version>` and push the tag.
    The workflow runs CI on it, finds the version on crates.io, publishes nothing, and creates the GitHub release; a tag pushed before the hand publish fails instead, at the authentication step, because the publisher is not configured yet.

## The npm package

The npm package `starlink-ast` is the library compiled to WebAssembly with its TypeScript layer, built from `js/` and the `ast-js` crate by `tools/build_js.sh`.
It has its own version sequence, independent of the crates':

- The version lives in `js/package.json` alone (and in `js/package-lock.json`, which `npm version` keeps in step); `ast-js` is not published and its own version does not change.
- The tag is `js-v<version>`, for example `js-v0.1.0`.
- The changelog is `js/CHANGELOG.md`, and the news fragments are in `js/newsfragments/`.
- `js/README.md` records the `starlink-ast` crate version the package is built from, since it depends on the crate by path; `tools/build_js.sh` holds that record to the crate's `Cargo.toml`.

Every release of the package:

1. Assemble the package's news fragments with `tools/news.sh build js <version>`, and edit the new section of `js/CHANGELOG.md` as step 1 of [Every release](#every-release) describes.
2. Decide the version by Semantic Versioning, with the TypeScript declarations, `js/dist/*.d.ts`, as the public API: there is no `cargo-semver-checks` for them, so compare the built declarations with the last published ones (`npm pack starlink-ast@<last>` and unpack it).
   While the version is `0.y.z`, a change that breaks a caller raises `y`, and a new crate version that changes what the package's methods return counts as one.
3. In `js/`, run `npm version <version> --no-git-tag-version`, which sets `package.json` and `package-lock.json`.
4. Build and test as the release will, with the pinned `wasm-opt` first on `PATH` (`PATH="$(tools/install_binaryen.sh <dir>):$PATH"`): `tools/build_js.sh --require-wasm-opt --check-size --test --typecheck`; `npm pack --dry-run` in `js/` lists what would be uploaded.
5. Commit the changes of steps 1 and 3, with the removed fragments, as `js: release <version>`, merge it to `main`, tag the commit that lands on `main` as `js-v<version>`, and push the tag.
6. Pushing the tag runs `.github/workflows/release.yml`, which runs the CI workflow on the tagged commit and, if it passes, builds the package with `wasm-opt` and publishes it with provenance.
   It authenticates with npm Trusted Publishing, exchanging a GitHub OIDC token for a short-lived publish token, which npm supports from version 11.5.1; no npm token is stored in the repository.
   It refuses a tag whose version differs from `js/package.json` or is not in `js/CHANGELOG.md`, and publishes nothing if that version is already on npm, so a failed run can be run again.
7. The workflow then creates the GitHub release, titled `starlink-ast for npm <version>`, with the version's changelog section as its notes.

### The first release of the package

npm configures a trusted publisher on the package's settings page, which exists only once the package does, so the first version is published by hand, as the crate's was, and the tag is pushed after that:

1. Follow steps 1 and 3 to 5 above, stopping before the tag is pushed.
2. On npmjs.com, sign in to an account with two-factor authentication.
3. From the release commit on `main`, with the pinned `wasm-opt` on `PATH` as in step 4 above, build with `tools/build_js.sh --require-wasm-opt --check-size --test --typecheck`, then in `js/` run `npm publish --access public`.
   A package published from a workstation carries no provenance; the releases the workflow publishes do.
4. On the package's page, open Settings, Trusted Publisher, and add a GitHub Actions publisher with organization `Starlink`, repository `starlink-ast-rs` and workflow `release.yml`, leaving the environment blank.
   Like the crates.io publisher it is tied to the repository's owner and name.
5. Under Settings, Publishing access, require two-factor authentication and disallow tokens, so the workflow is the only way to publish.
6. Add maintainers, so nothing depends on one account.
7. Tag the release commit `js-v<version>` and push the tag: the workflow runs CI, finds the version on npm, publishes nothing, and creates the GitHub release.
