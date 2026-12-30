# News fragments

Each change that a user of a published package should hear about comes with a news fragment, a small Markdown file in that package's `newsfragments/` directory.
At a release [towncrier](https://towncrier.readthedocs.io) assembles the package's fragments into a new section at the top of its changelog and removes them, as [releasing.md](releasing.md) describes.
Do not add a change to a changelog by hand: write a fragment.

| Package | Fragments | Changelog |
| --- | --- | --- |
| `starlink-ast`, the crate | `crates/starlink-ast/newsfragments/` | `crates/starlink-ast/CHANGELOG.md` |
| `starlink-ast-egui`, the egui backend | `crates/starlink-ast-egui/newsfragments/` | `crates/starlink-ast-egui/CHANGELOG.md` |
| `starlink-ast` on npm | `js/newsfragments/` | `js/CHANGELOG.md` |

A change that users of two packages see has a fragment in each, written for that package's users.
A change to the crate that alters what the npm package's methods return is one of these.
The crates that are not published have no fragments.

## Naming

Name the file `<PR number>.<type>.md`, for example `104.bugfix.md`.
A change whose pull request has no number yet uses `+<slug>.<type>.md`, for example `+sip-inverse.bugfix.md`.
A pull request with several fragments of one type adds a counter, for example `122.feature.1.md` and `122.feature.2.md`.
The name only keeps the fragments apart; it is not written to the notes.

The type decides the heading that the fragment appears under:

| Type | Heading | Use it for |
| --- | --- | --- |
| `breaking` | Changes that may break existing code | Code that compiled, or worked, and now does not |
| `behavior` | Changes in behavior | Documented or long-standing behavior that changes, including numerical results |
| `feature` | New features | New classes, functions, attributes, encodings or cargo features |
| `hardening` | Hardening against corrupt input | Panics, or unbounded work or memory, on corrupt or malicious input |
| `performance` | Performance | Changes that make something materially faster or smaller |
| `serialization` | Serialization fixes | Reading and writing dumps, FITS headers, MOCs, STC-S, XML or YAML |
| `bugfix` | Bug fixes | Everything else that gave a wrong answer or an error |
| `doc` | Documentation | Changes to the guide or the reference that users should know about |
| `build` | Build and test changes | The minimum Rust version, dependencies, what the archive carries |

A `breaking` fragment means that the next release raises `y` in `0.y.z`.

## Writing the text

Write one to three sentences on the effect a user sees, not how the code changed.
Say what was wrong and what happens now, name the public types, methods and attributes involved, and give the trigger if it is not obvious.
Compare with the last published version: a fault that no published version had, such as one in a class added since, needs no fragment.
If a fragment that is already there describes the same thing, change it rather than add another.

Use Markdown with one sentence to a line, and do not start with a dash: towncrier adds it.
Do not number the pull request, name a commit or cite the C source.

A good fragment:

```markdown
`FitsChan::remove_tables` with a blank key now removes every table.
It used to remove every other table and then return an error.
```

One that is too detailed:

```markdown
With a blank key, `remove_tables` removed the table at each index in turn while the KeyMap shrank, so it removed every other table and then returned `Mpind`.
The loop now iterates from the end.
```

## Checking

`tools/news.sh` runs towncrier, which it fetches with `uvx` or `pipx`:

```shell
tools/news.sh preview starlink-ast        # the notes that the fragments make
tools/news.sh check origin/main           # what CI checks, over the committed changes
```

CI checks each pull request.
It fails if a fragment's name has a type that is not in the table, or if the source of a package has changed and the pull request has no new fragment for it.
A pull request that changes nothing a user would notice, such as a refactoring, can be labeled `no news` to skip the check.
