# Simple IDE

A small, fast desktop IDE: a file tree, terminals and a text editor in one window. Native, GPU-drawn, written in Rust on
GPUI. Dark.

# [▶ Demo](docs/demos/README.md)

Short clips of every feature: what is pressed and what happens.

## What it does

- **Terminals**: tabs, splits and panels that can be moved to any edge; a running program is not closed without a question.
- **Editor**: opens, edits and saves text files; syntax highlighting for 21 languages; Markdown preview with local images.
- **File tree**: create, rename, copy, paste, delete to the trash, select several rows, open a folder in a terminal, paste
  files from a file manager and images from the clipboard.
- **Claude Code**: a chat in the window's terminal is connected at once, one elsewhere with `/ide`, and the open
  file and the selected text join its context (of a selection over 64 KB, only the file).
  Add to Chat puts a file or selected lines into its prompt, and a change it asks about opens in a tab with Accept,
  Edit and Reject. It is always on: while a folder is open, a file with the connection's key is in the `ide` folder of
  `~/.claude`.
  `CLAUDE_CODE_AUTO_CONNECT_IDE=false` in your environment keeps the chats in the window's terminals from connecting.
- **Agent tools (MCP)**: Claude Code, Codex and other agents see the open file and the selection, show you files
  and run commands in terminals you can watch. Your own terminals they use only after you allow it. Off until you switch
  it on: the button with the robot in the title bar, which also shows how to connect an agent.
  A tab an agent opened is yours once you click into it; after Return to Agent it types there again without asking, also where
  you logged in with `ssh` or `sudo`: use a tab of your own for that, or start the terminal again.
- **Projects**: recent folders on the start screen, and a layout that comes back at the next launch.
- **Updates**: the installed app looks for a new release on GitHub, downloads it and offers it. On macOS and
  Windows the program from the archive updates itself in its folder; for `Simple IDE.app` this is not tried yet. No connection,
  no message.

What changed in each version: [CHANGELOG.md](CHANGELOG.md).
Questions, bugs and proposals: open an issue. Code: [how to contribute](CONTRIBUTING.md).

## Platforms

| System | State |
|---|---|
| Linux x86_64 | Released, with an installer and updates |
| macOS (Apple silicon) | [With Homebrew](#install-on-macos); also released as an app and as an archive, not signed; the program from the archive updates itself in its folder, for the app this is not tried yet |
| Windows x86_64 | Released as an archive, not signed. Terminals need Windows 10 1809 or later and end with the window, also at a restart or an update. Checked on one Windows PC with an NVIDIA card; copying with the mouse, switching the keyboard language and network folders were not tried. Deleting to the trash does not work yet |

On Windows, unpack the archive into a folder of its own and keep `simple-ide.exe` and `simple-ide-terminal-host.exe`
together in it.

Linux needs a Vulkan driver, a Wayland or X11 session, fontconfig with a monospace font, libxkbcommon (and
libxkbcommon-x11 on X11). Deleting to the trash uses `gio`.

Every [release](https://github.com/Dell-/simpleide/releases/latest) holds an archive for each of the three, and the app for macOS, and says how to run it.

## Install on macOS

On a Mac with Apple silicon, with [Homebrew](https://brew.sh):

```sh
brew install dell-/tap/simple-ide
simple-ide <folder>
```

To start it from its icon too, add the app to Applications once. If an older `Simple IDE.app` is there, move it to the
Trash first:

```sh
ln -sfn "$(brew --prefix)/opt/simple-ide/Simple IDE.app" /Applications/
```

Update and uninstall:

```sh
brew update && brew upgrade dell-/tap/simple-ide

rm "/Applications/Simple IDE.app"    # only if you added the icon
brew uninstall simple-ide
```

## Install on Linux

From a release, with [`gh`](https://cli.github.com):

```sh
gh release download --repo Dell-/simpleide --pattern '*linux-x86_64.tar.gz'
tar xzf simple-ide-*-linux-x86_64.tar.gz
./simple-ide <folder>
```

This runs the app without installing it, and only an installed copy updates itself. To install it for the current user,
with a menu entry and no root, build it from a checkout:

```sh
tools/install/linux.sh              # build and install; the same command updates
tools/install/linux.sh --uninstall
```

## Build from source

Every system needs [Git](https://git-scm.com) and [rustup](https://rustup.rs). The Rust version is in
`rust-toolchain.toml`; `rustup` installs it at the first build.

```sh
git clone https://github.com/Dell-/simpleide.git
cd simpleide
```

### 1. Tools of the system

**Linux.** A C compiler, `pkg-config` and the development packages of the window system. On Ubuntu 24.04 or Debian:

```sh
sudo apt install build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libx11-xcb-dev \
  libwayland-dev libfontconfig-dev libfreetype-dev libvulkan-dev
```

**macOS** (Apple silicon). Xcode, not only its command line tools: the build compiles Metal shaders. Then:

```sh
sudo xcode-select --switch /Applications/Xcode.app
xcrun metal --version    # if it is missing: xcodebuild -downloadComponent MetalToolchain
```

**Windows** (x86_64). Visual Studio Build Tools with the "Desktop development with C++" workload. It brings the MSVC
linker and the Windows SDK, whose `fxc.exe` compiles the shaders. In PowerShell:

```powershell
winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

If the build does not find `fxc.exe`, set `GPUI_FXC_PATH` to its full path.

### 2. Build and run

The same on every system:

```sh
cargo build --release --locked -p simple-ide
```

A build can leave components out. List the ones to build in `components.local` at the repository's root (git ignores
it), one a line, `#` starts a comment; the names are the component features of `crates/app/Cargo.toml`. A component that
needs another is listed with it. `tools/install/linux.sh` reads the file and prints what it
leaves out; a plain `cargo` command does not read it. Without the file everything is built. A component added to the repository later is left out until you add it.

The program is `target/release/simple-ide` (`simple-ide.exe` on Windows). To build and open a folder at once:

```sh
cargo run --release --locked -p simple-ide -- <folder>
```

## Develop

[How to contribute](CONTRIBUTING.md), [the architecture and its rules](docs/ARCHITECTURE.md),
[how to write a component](docs/COMPONENTS.md).

## Licence

Copyright 2026 Andrii Hurzhii. Licensed under the [Apache License 2.0](LICENSE). Whoever distributes Simple IDE or a work
based on it keeps the copyright notices and passes on the attribution in [NOTICE](NOTICE).
