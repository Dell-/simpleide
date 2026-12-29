# Architecture

The structure of Simple IDE and the rules that hold it. The rules `AR-n` are binding; `tools/checks/architecture.sh` holds
many of them as checks `MC-n` and prints `MC-n: <file>:<line>: <what>` for each breach.

## Goals
- Fast before everything: no blocking work on the UI thread, no repaint while idle, only the visible rows are built.
- Linux, macOS and Windows from one code base.
- A small dark window, whose parts can be left out one by one.

## Layers
| Layer | Folders | May depend on |
|---|---|---|
| Program | `crates/app` | everything; it lists the components of the build |
| Window | `crates/frame` | the contract, the theme and the domain crates; no component |
| Components | `components/<name>` | the contract, the theme, their own domain crate, points crates; no other component |
| Points | `components/<name>/points` | the contract only: what other components may contribute to `<name>` |
| Contract and theme | `crates/contract`, `crates/theme` | `gpui-kit` only |
| Domain | the other `crates/` | no user interface: std and a few libraries |

A component gives the window *items* (a terminal, a file) and *contributions* to the extension points of other parts. The
window knows both only through the contract. [How to write a component](COMPONENTS.md).

The work area is a set of panels that never overlap and share the space in proportion. A panel holds tabs of one kind.

## Rules
### Dependencies
- **AR-1** No crate, module or trait is created empty or for a later feature.
- **AR-2** GPUI comes only through `gpui-kit`, so one copy of it is built. Outside the
  dev-dependencies of the tests nobody depends on `gpui` directly.
- **AR-3** A domain crate depends on no UI crate, and its public types are its own.
- **AR-4** Only `terminal` depends on `alacritty_terminal`, only `file_tree` on `notify`, and there only its module `disk`.
- **AR-11** Every dependency is under an allowed licence ([CONTRIBUTING.md](../CONTRIBUTING.md)). The one changed
  dependency, `gpui-base`, is built from our public fork and pinned by commit.
- **AR-15** A change of `crates/contract` changes the component guide and the sample component with it. Their contract
  versions are equal. An incompatible change of the terminal protocol raises its number.
- **AR-16** Components do not depend on each other, on the window or on the program. The window names no component.
- **AR-17** No part assumes that another is there: the window works with any set of components, also with none. A component
  that is off runs nothing.
- **AR-23** The base editor has no grammar library: it colours the painted lines by its own rules.

### Code
- **AR-5** Code for one operating system stands only in modules named `os`, in key bindings and in tests.
- **AR-6** Texts for the user live in the `text` modules of the GPUI-free crates, in `workbench`, or in the component they
  belong to. No other place makes a sentence for the user.
- **AR-7** Threads talk by channels and callbacks. No global mutable state.
- **AR-8** An item does not know where it is placed: it gets a size and the focus.
- **AR-9** The layout does not know the kinds of items, and the window knows no kind's internals.
- **AR-10** Tests that link GPUI live in the one test target `app` of `crates/app`, because each such binary is large.
- **AR-14** No source file over 600 lines, tests aside: split it by responsibility.

### The user's files
- **AR-18** Inside a project the program writes only its `.side` folder, only after a change by the user, and only when the
  content changes. It never writes an ignore file. The user's own files are written by AR-22 alone.
- **AR-19** Nothing read from `.side` names a program, a command, an environment, an absolute path or the state of one
  machine: a project from a stranger must not be able to start anything.
- **AR-22** One writer of the user's files, `editor::save`: for a save the user asked for and for the automatic one after an edit.
  It replaces the file in one step, after a look whether the file changed on disk.
- **AR-24** A large file is never held whole. Its memory does not grow with its size beyond a line index, and its reads run
  on a thread of its tab.

### Threads and places
- **AR-20** The list of recent projects changes only when the user opens or removes one.
- **AR-21** A recent project's folder is checked on a thread of its own, since a dead network folder can block for minutes.
- **AR-30** Only `terminal::lookup` looks for a program. It never runs what it looks for.

### AI agents
- **AR-25** Text goes to an agent's terminal only by the user's action.
- **AR-26** An agent's own data is read. It is deleted only by a supported operation, after a confirmation and a new check.
- **AR-27** The home folders of the agents are passed in at the start. Tests use homes of their own, never the user's.
- **AR-28** The readers of an agent's sessions open no socket and start no process.
- **AR-29** The program keeps its own data about sessions in its own folder, apart for each agent, with locks and atomic
  replace.

## Checks
| Check | Holds |
|---|---|
| MC-1, MC-2, MC-9, MC-19 | which crate may depend on which; no user interface in the domain crates; no grammar |
| MC-3, MC-26 | code for one operating system, and `/proc`, only in `os` modules |
| MC-4 | licences: `cargo deny check licenses` |
| MC-6 | at most 600 lines a file |
| MC-8 | no personal paths or private addresses |
| MC-10 | no GPUI test target outside `crates/app` |
| MC-11 | versions of the contract and the protocol; after an intended change `tools/checks/record-versions.sh` |
| MC-12, MC-13, MC-18, MC-22 | who may write or delete files |
| MC-14, MC-15, MC-20, MC-34 | where folders are checked and the environment is read |
| MC-16, MC-27 | the window names no kind; a component reads only its own points |
| MC-17, MC-23 | tests with a shell use a home of their own; no test starts a real agent |
| MC-21 | no sockets and processes in the readers |
| MC-24 | keys are bound only by the frame's one binder, from the rows that parts give |
| MC-25 | one way to close a window, which asks about unsaved work and running programs |
| MC-28, MC-32 | libraries of the editor in their places; one implementation of find |
| MC-29 | one place that looks for programs |
| MC-30 | the reasons why a file did not open are worded once |
| MC-31 | the pinned `gpui-base` is the one that is built |
| MC-33 | a build that needs a helper is not offered to an app that installs none |
| MC-35 | no menu that a library brings by itself |
