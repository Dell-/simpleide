# Contributing

Report a bug or propose a change in an issue. Pull requests are switched off. Each version is published as one commit.
Code in an issue, a patch for example, is welcome: it is accepted
under the [Apache License 2.0](LICENSE), taken over with its author's name and comes with the next version.

The rules below hold for such code.

## Code
- Failing test first, then the smallest code that makes it pass. A bug fix starts with a test that reproduces the bug.
- Few, deliberate tests: one behaviour each. Name the realistic bug that would make the test fail; if there is none, do not
  write it. Read the existing tests first and extend one where you can.
- Tests are deterministic: temporary folders, no network, no real display, never the user's home folder.
- Never weaken or delete a test to make it pass.
- The structure in [ARCHITECTURE.md](docs/ARCHITECTURE.md) is binding: its rules `AR-n` and checks `MC-n`.
- The window shows no button, menu entry, key or message that was not agreed on in an issue. That includes what a library
  adds by itself.
- Comments and texts are in English. A comment says what the code does and why, for a reader who has only this repository.

## Dependencies
- Allowed licences: MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, 0BSD, CC0-1.0, Unicode-3.0, BSL-1.0, and
  MPL-2.0 for unmodified dependencies. Never GPL, LGPL, AGPL or another copyleft licence, and no code copied from such a
  project. `cargo deny check licenses` checks it.
- A new dependency needs an agreement in an issue.

## Files
No personal paths, host names, addresses, keys or names of private projects in any file.

## Before you send code
```sh
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p <crate> <filter>
tools/checks/architecture.sh
```
