#!/usr/bin/env bash
# Mechanical architecture checks (MC-1, MC-2, MC-3, MC-6, MC-8, MC-9, MC-10, MC-11, MC-12, MC-13, MC-14, MC-15, MC-17, MC-19, MC-20, MC-21, MC-22, MC-23, MC-24, MC-25, MC-26, MC-27, MC-28, MC-29, MC-30, MC-31, MC-32, MC-33, MC-34, MC-35, MC-36).
# Runs every check, prints `MC-n: <file>:<line>: <what>` per failure, exits 1 if any failed.
set -uo pipefail
# ARCH_ROOT is the tree the checks walk (the script test plants violations in a copy); the default is this repository.
cd "${ARCH_ROOT:-$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/../..}"

failed=0
fail() { echo "MC-$1: $2"; failed=1; }

# Files allowed to hold OS-specific cfg outside os.rs, os/, tests (MC-3); none at present.
CFG_ALLOWED=()
DOMAIN_CRATES=(agent_link agent_sessions claude_code codex component_set git ide_link layout local_link window_link workbench file_tree terminal update editor)

# cargo tree's output on stdout; on a failure (a stale lock) cargo's last line, from a second run, as the message.
tree() {
  timeout 120 cargo tree --locked "$@" 2>/dev/null || { timeout 120 cargo tree --locked "$@" 2>&1 >/dev/null | tail -n 1; return 1; }
}

allowed_deps() {
  case "$1" in
    agent_sessions | component_set | git | layout | update) echo "" ;;
    workbench) echo "getrandom hmac libc rustix sha2 windows-sys" ;;
    editor) echo "image local_link regex rustix similar" ;;
    claude_code) echo "agent_sessions rustix serde_json" ;;
    codex) echo "agent_sessions rustix serde_json" ;;
    file_tree) echo "log notify objc2-foundation" ;;
    agent_link) echo "local_link log serde_json" ;;
    ide_link) echo "local_link log serde_json tungstenite" ;;
    local_link) echo "getrandom log rustix serde_json" ;;
    window_link) echo "local_link log" ;;
    terminal) echo "alacritty_terminal libc polling rustix signal-hook windows-sys" ;;
    contract | theme) echo "gpui-kit" ;;
    # The frame: no component, no domain crate but the ones its window shows; `simple-ide` holds the composition.
    frame) echo "component_set contract gpui-kit image jiff layout local_link log theme update window_link workbench" ;;
    simple-ide) echo "agent_link contract frame terminal update workbench" ;;
    # A component crate: the contract, the shared look, the kit, log and the domain crates; no other component, never
    # the frame.
    component) echo "contract theme gpui-kit image log agent_link editor file_tree futures git ide_link layout serde_json terminal update workbench" ;;
    # A points crate holds the types of a point.
    points) echo "contract" ;;
  esac
}

# The package name of the crate whose manifest this is.
package_name() { awk -F'"' '/^name *=/ { print $2; exit }' "$1"; }

# The package names of every crate under components/, one per line.
component_packages() {
  local manifest
  for manifest in components/*/Cargo.toml components/*/points/Cargo.toml; do
    [[ -f "$manifest" ]] && package_name "$manifest"
  done
}

# The package names of the points crates, one per line: a component may depend on them (MC-9).
points_packages() {
  local manifest
  for manifest in components/*/points/Cargo.toml; do
    [[ -f "$manifest" ]] && package_name "$manifest"
  done
}

# Package $1's direct dependencies against the allowed set of kind $2; $3 is the manifest named in a failure; a "lack"
# is a failure only with $4 = strict (a component's own dependencies are optional or none); $5 names more packages that
# are allowed but not required.
check_deps() {
  local p=$1 kind=$2 manifest=$3 strict=$4 more=${5:-} out got want name
  if ! out=$(tree -e normal --target all --depth 1 --prefix none -p "$p"); then
    fail 1 "$manifest:1: cargo tree -p $p failed: $(echo "$out" | tail -n 1)"
    return
  fi
  got=$(echo "$out" | tail -n +2 | awk '{print $1}' | sort -u | tr '\n' ' ')
  want=$(allowed_deps "$kind" | tr ' ' '\n' | sort -u | tr '\n' ' ')
  for name in $got; do
    [[ " $want $more " == *" $name "* ]] || fail 1 "$manifest:1: $p has the extra dependency $name"
  done
  [[ "$strict" == strict ]] || return 0
  for name in $want; do
    [[ " $got " == *" $name "* ]] || fail 1 "$manifest:1: $p lacks the dependency $name"
  done
}

mc1_deps() {
  local crates name
  crates=$(ls crates | tr '\n' ' ')
  [[ "$crates" == "agent_link agent_sessions app claude_code codex component_set contract editor file_tree frame git ide_link layout local_link terminal theme update window_link workbench " ]] || fail 1 "crates/: expected agent_link agent_sessions app claude_code codex component_set contract editor file_tree frame git ide_link layout local_link terminal theme update window_link workbench, found $crates"
  local p manifest
  for p in agent_link agent_sessions claude_code codex component_set git ide_link layout local_link window_link workbench file_tree terminal update editor contract theme; do
    check_deps "$p" "$p" "crates/$p/Cargo.toml" strict
  done
  check_deps frame frame crates/frame/Cargo.toml strict
  # A domain crate's tests may not reach a crate its code may not.
  for p in "${DOMAIN_CRATES[@]}"; do
    while IFS= read -r name; do
      [[ " $(allowed_deps "$p") " == *" $name "* ]] || fail 1 "crates/$p/Cargo.toml:1: $p has the extra dev-dependency $name"
    done < <(awk '/^\[/ { dev = $0 ~ /dev-dependencies/; next } dev && /^[a-z0-9_-]+ *[=.]/ { sub(/[ .=].*/, ""); print }' \
      "crates/$p/Cargo.toml" | grep -Fx -f <(workspace_crates))
  done
  # The product may hold any component as a dependency, no other crate that is not listed.
  check_deps simple-ide simple-ide crates/app/Cargo.toml strict "$(component_packages | tr '\n' ' ')"
  for manifest in components/*/Cargo.toml; do
    [[ -f "$manifest" ]] && check_deps "$(package_name "$manifest")" component "$(dirname "$manifest")/Cargo.toml" loose "$(points_packages | tr '\n' ' ')"
  done
  for manifest in components/*/points/Cargo.toml; do
    [[ -f "$manifest" ]] && check_deps "$(package_name "$manifest")" points "$(dirname "$manifest")/Cargo.toml" loose
  done
}

mc1_names() {
  local dir named hit
  # The frame-side crates and the scripts name no component's path; tests of the scripts plant such names.
  for dir in components/*/; do
    [[ -d "$dir" ]] || continue
    named=${dir%/}
    while IFS= read -r hit; do
      fail 1 "$(echo "$hit" | cut -d: -f1,2): names the component path $named"
    done < <(grep -rnF "$named" crates/contract crates/theme crates/frame tools --include=*.sh --include=*.rs --include=*.toml \
      --exclude=test-architecture.sh 2>/dev/null)
  done
  # `contract` names no workspace crate in its code; a comment may name one.
  while IFS= read -r hit; do
    fail 1 "$(echo "$hit" | cut -d: -f1,2): contract names a workspace crate"
  done < <(grep -rnE '(^|[^A-Za-z0-9_])(component_set|layout|workbench|file_tree|terminal|update|theme|[a-z_]+_component|[a-z_]+_points)::' \
    crates/contract/src --include=*.rs | grep -vE '^[^:]+:[0-9]+:\s*//')
  # The composition uses no terminal type but in the helper's source, and the helper links no window code.
  local helper=crates/app/src/terminal_host.rs
  while IFS= read -r hit; do
    fail 1 "$(echo "$hit" | cut -d: -f1,2): terminal types outside the terminals' helper"
  done < <(grep -rnE '(^|[^A-Za-z0-9_])terminal::' crates/app/src --include=*.rs |
    grep -vE "^$helper:|^[^:]+:[0-9]+:\s*//")
  while IFS= read -r hit; do
    fail 1 "$(echo "$hit" | cut -d: -f1,2): the terminals' helper names window code"
  done < <(grep -nHE '(^|[^A-Za-z0-9_])(simple_ide|frame|workbench|contract|theme|component_set|update|gpui[a-z_]*|[a-z_]+_component)([^A-Za-z0-9_]|$)' "$helper" |
    grep -vE '^[^:]+:[0-9]+:\s*//')
}

mc2() {
  local c out
  for c in "${DOMAIN_CRATES[@]}"; do
    if ! out=$(tree -e normal,dev --target all --prefix none -p "$c"); then
      fail 2 "Cargo.lock:1: cargo tree -p $c failed: $(echo "$out" | tail -n 1)"
      continue
    fi
    while read -r line; do
      fail 2 "crates/$c/Cargo.toml:1: $c depends on $line"
    done < <(echo "$out" | grep -E '^gpui')
  done
}

mc3() {
  local hit f
  while IFS= read -r hit; do
    [[ "$hit" == crates/file_tree/src/disk.rs:* ]] || fail 3 "$hit: notify used outside file_tree/src/disk.rs"
  done < <(grep -rnE '(^|[^A-Za-z0-9_.])notify::' crates components --include=*.rs)

  for f in crates/file_tree/src/model.rs crates/file_tree/src/sort.rs; do
    while IFS= read -r hit; do
      fail 3 "$f:${hit%%:*}: disk access in a pure module"
    done < <(grep -nE '\b(disk|notify|list_directory|FolderWatch|WatchError)\b' "$f" | grep -vE '^[0-9]+:\s*//')
  done

  while IFS= read -r hit; do
    fail 3 "$hit: unsafe in workbench outside os.rs and os/windows.rs"
  done < <(grep -rnwF unsafe crates/workbench/src --include=*.rs | grep -vE '^crates/workbench/src/(os|os/windows)\.rs:|^[^:]+:[0-9]+:\s*//')

  # The other files named here hold the `unsafe` of their systems.
  while IFS= read -r hit; do
    fail 3 "$hit: unsafe in terminal outside os.rs, os/{host,mac,shell_env,windows,windows_access,windows_helper}.rs and host_pty.rs"
  done < <(grep -rnwF unsafe crates/terminal/src --include=*.rs |
    grep -vE '^crates/terminal/src/(os\.rs|os/(host|mac|shell_env|windows|windows_access|windows_helper)\.rs|host_pty\.rs):|_tests\.rs:|^[^:]+:[0-9]+:\s*//')

  while IFS= read -r hit; do
    fail 3 "$hit: libc used in terminal outside os/mac.rs"
  done < <(grep -rnF 'libc::' crates/terminal/src --include=*.rs |
    grep -vE '^crates/terminal/src/os/mac\.rs:|^[^:]+:[0-9]+:\s*//')

  local allowed a first
  while IFS= read -r f; do
    case "$f" in
      */os.rs | */os/* | crates/*/tests/* | components/*/tests/* | *_tests.rs) continue ;;
    esac
    allowed=0
    for a in "${CFG_ALLOWED[@]+"${CFG_ALLOWED[@]}"}"; do [[ "$f" == "$a" ]] && allowed=1; done
    ((allowed)) && continue
    first=$(grep -n '#\[cfg(test)\]' "$f" | head -n 1 | cut -d: -f1)
    while IFS= read -r hit; do
      [[ -n "$first" && "${hit%%:*}" -gt "$first" ]] && continue
      fail 3 "$f:${hit%%:*}: OS-specific cfg outside os.rs, os/ or tests"
    done < <(grep -nE 'cfg!?\([^]]*\b(unix|windows|target_os|target_family)\b' "$f")
  done < <(find crates components -name '*.rs' | sort)
}

# MC-26: the process table is read only behind a platform seam: `/proc` in a code line of a file named os.rs or under os/.
mc26() {
  local hit
  while IFS= read -r hit; do
    case "${hit%%:*}" in
      */os.rs | */os/* | *_tests.rs) continue ;;
    esac
    fail 26 "$hit: the process table is read outside a platform seam (os.rs, os/)"
  done < <(grep -rnF '/proc' crates/*/src components/*/src --include=*.rs | grep -vE '^[^:]+:[0-9]+:\s*//')
}

# MC-24: one binder of keys. `bind_keys(`, `clear_key_bindings(` and `KeyBinding::` stand in a code line under
# `components/*/src` or `crates/*/src` only in the frame's binder. Comment lines are skipped.
mc24() {
  local hit
  while IFS= read -r hit; do
    [[ "${hit%%:*}" == crates/frame/src/shortcuts/binder.rs ]] && continue
    fail 24 "$hit: a key binding outside the frame's binder"
  done < <(grep -rnE 'bind_keys\(|clear_key_bindings\(|KeyBinding::' crates/*/src components/*/src --include=*.rs |
    grep -vE '^[^:]+:[0-9]+:\s*//')
}

# MC-27: a host reads its own points only. Under `components/<id>/src` a call `.of::<T>()` names a
# type of the component's own points crate (`<id>_points::T`, or a `T` imported from it in that file); a component with
# no points crate makes none. Tests excluded as MC-6, comment lines skipped.
mc27() {
  local f id own first hit line type name
  while IFS= read -r f; do
    case "$f" in
      */tests/* | *_tests.rs | */tests.rs) continue ;;
    esac
    id=${f#components/}
    id=${id%%/*}
    own=${id//-/_}_points
    first=$(grep -n '#\[cfg(test)\]' "$f" | head -n 1 | cut -d: -f1)
    while IFS= read -r hit; do
      line=${hit%%:*}
      [[ -n "$first" && "$line" -gt "$first" ]] && continue
      type=${hit#*.of::<}
      type=${type%%>*}
      name=${type##*::}
      [[ "$type" == "$own"::* ]] && continue
      [[ "$type" != *::* ]] && grep -qE "^use ${own}::.*\b${name}\b" "$f" && continue
      fail 27 "$f:$line: reads a point (.of::<$type>()) that is not of its own points crate $own"
    done < <(grep -nE '\.of::<[^>]+>\(\)' "$f" | grep -vE '^[0-9]+:\s*//')
  done < <(find components -path '*/src/*' -name '*.rs' | sort)
}

# MC-28, tests excluded as MC-6, comment lines skipped. The `jiff` part: no component names `jiff`;
# the frame owns the one conversion. The `image` part: `image::` only in the decoder and in the Editor's image
# item, which needs the crate's frame type for the GPU, and where the frame gives an X11 window the app's own icon. The
# `similar` part: `similar::` only in the compare module.
mc28() {
  local hit
  while IFS= read -r hit; do
    case "${hit%%:*}" in
      */tests/* | *_tests.rs | */tests.rs) continue ;;
    esac
    fail 28 "$hit: a component names jiff (time comes through Ports.clock)"
  done < <(grep -rnw 'jiff' components/*/src --include=*.rs | grep -vE '^[^:]+:[0-9]+:\s*//')
  while IFS= read -r hit; do
    case "${hit%%:*}" in
      */tests/* | *_tests.rs | */tests.rs) continue ;;
      crates/editor/src/picture.rs | crates/editor/src/picture/* | components/*/src/image_item.rs) continue ;;
      crates/frame/src/os.rs) continue ;;
    esac
    fail 28 "$hit: names image:: outside the decoder and the image item"
  done < <(grep -rnE '(^|[^A-Za-z0-9_:])(::)?image::' crates/*/src components/*/src --include=*.rs | grep -vE '^[^:]+:[0-9]+:\s*//')
  while IFS= read -r hit; do
    case "${hit%%:*}" in
      */tests/* | *_tests.rs | */tests.rs) continue ;;
      crates/editor/src/compare.rs | crates/editor/src/compare/*) continue ;;
    esac
    fail 28 "$hit: names similar:: outside the compare module"
  done < <(grep -rnE '(^|[^A-Za-z0-9_:])(::)?similar::' crates/*/src components/*/src --include=*.rs | grep -vE '^[^:]+:[0-9]+:\s*//')
}

# MC-19 (AR-23): the Editor brings no grammar; a language component brings its own.
mc19() {
  local p out name
  for p in editor editor-component editor-points; do
    if ! out=$(tree -e normal --target all --prefix none -p "$p"); then
      fail 19 "Cargo.lock:1: cargo tree -p $p failed: $(echo "$out" | tail -n 1)"
      continue
    fi
    for name in $(echo "$out" | awk '$1 ~ /^tree-sitter/ || $1 == "syntect" { print $1 }' | sort -u); do
      fail 19 "Cargo.lock:1: $p depends on $name"
    done
  done
}

# MC-30 (AR-6): why a file did not open is worded in `editor::text`, never in a component.
mc30() {
  local hit
  while IFS= read -r hit; do
    fail 30 "$hit: words a reason a file did not open outside editor::text (AR-6)"
  done < <(grep -rnE 'not a text file|permission denied|it no longer exists|not a regular file|not enough room' \
    components/*/src --include=*.rs | grep -vE '^[^:]+:[0-9]+:\s*//')
}

# MC-25: the window's one way out. Under `crates/app/src` and `crates/frame/src`, `on_window_should_close` and
# `on_close_window` appear in code lines only in `window/close_guard.rs`, and `remove_window(` only there and once in
# `window/restart.rs` (the update's restart). Comment lines are skipped; tests are excluded as MC-6.
mc25() {
  local hit file kept window_hits=0
  while IFS= read -r hit; do
    file=${hit%%:*}
    case "$file" in
      */window/close_guard.rs) continue ;;
      */window/restart.rs)
        if [[ "$hit" == *'remove_window('* && "$hit" != *on_window_should_close* && "$hit" != *on_close_window* ]]; then
          ((++window_hits > 1)) && fail 25 "$hit: a second remove_window( in window/restart.rs (only the restart port's)"
          continue
        fi
        ;;
    esac
    kept=${hit#*:*:}
    fail 25 "$hit: the window's way out (${kept//[[:space:]]/ }) outside window/close_guard.rs"
  done < <(grep -rnE 'on_window_should_close|on_close_window|remove_window\(' crates/app/src crates/frame/src --include=*.rs | grep -vE '^[^:]+:[0-9]+:\s*//')
}

mc6() {
  local f n
  while IFS= read -r f; do
    n=$(awk '/#\[cfg\(test\)\]/ { exit } { c++ } END { print c + 0 }' "$f")
    ((n <= 600)) || fail 6 "$f:1: $n lines before the tests (limit 600)"
  done < <(find crates components -path '*/src/*' -name '*.rs' ! -name '*_tests.rs' | sort)
}

# Only `run` (lib.rs) builds the per-user places from the real environment, and the launch facts (registry.rs) from the
# variables they captured; no test does.
mc15() {
  local hit
  while IFS= read -r hit; do
    case "${hit%%:*}" in
      crates/frame/src/lib.rs | crates/frame/src/registry.rs) continue ;;
    esac
    fail 15 "$(echo "$hit" | cut -d: -f1,2): Places::from_env outside crates/frame/src/lib.rs and registry.rs"
  done < <(grep -rn 'Places::from_env' crates/frame/src crates/app/src crates/app/tests | grep -vE '^[^:]+:[0-9]+:\s*//')
}

# MC-34: a window takes every place of the user from the launch facts. A code line reads a variable of the process
# in the frame only where the program is composed (lib.rs) and in the launch facts (registry.rs), and in Terminal nowhere.
mc34() {
  local hit manifest
  # Terminal is found by its package name: the scripts name no component's path (MC-1).
  manifest=$(grep -lx 'name = "terminal-component"' components/*/Cargo.toml | head -n1)
  [[ -n "$manifest" ]] || { fail 34 "components/*/Cargo.toml:1: no package terminal-component"; return; }
  while IFS= read -r hit; do
    case "${hit%:*}" in
      crates/frame/src/lib.rs | crates/frame/src/registry.rs) continue ;;
    esac
    fail 34 "$hit: reads a variable of the process"
  done < <(src_hits 'env::(var|var_os|vars|vars_os|home_dir)([^a-z_]|$)|env::[{][^}]*(var|home_dir)|(^|[^a-z_.])(var_os|vars_os|vars)[(]' crates/frame/src "$(dirname "$manifest")/src")
}

# MC-17: a test file that starts a shell (`Session::start(`, `spawn_message(`, `open_pty(`, `HostLink::start(`, or
# the app's `with_shell(` / `use_shell(`) names the temporary-HOME helper `temp_home_env`, so the shell never gets the real
# HOME. A comment line may name the entry points.
mc17() {
  local file
  while IFS= read -r file; do
    # Not a pipe: the second grep leaves at the first match, and the first one would report a broken pipe.
    grep -qE 'Session::start\(|spawn_message\(|open_pty\(|HostLink::start\(|with_shell\(|use_shell\(' <<<"$(grep -vE '^\s*//' "$file")" || continue
    grep -q 'temp_home_env' "$file" || fail 17 "$file:1: starts a shell without the temporary-HOME helper temp_home_env"
  done < <({ find crates/terminal/tests crates/app/tests/app -name '*.rs'; find crates/terminal/src -name '*_tests.rs'; } 2>/dev/null | sort)
}

# MC-18 (AR-22): the names of file-writing calls appear only in the allow-listed files (tests and comment lines skipped).
mc18() {
  local all='fs::write|File::create|File::options|\bOpenOptions\b|fs::rename|fs::copy|create_new|remove_file'
  local no_remove='fs::write|File::create|File::options|\bOpenOptions\b|fs::rename|fs::copy|create_new'
  local editor_os='\.write\(|\.append\(|\.create\(|\.truncate\(|fs::write|File::create|\bOpenOptions\b|fs::rename|fs::copy|create_new|remove_file'
  local f pat hit
  while IFS= read -r f; do
    pat=$all
    case "$f" in
      crates/workbench/src/side.rs | crates/workbench/src/side/* | crates/workbench/src/recent.rs | crates/workbench/src/record.rs) continue ;;
      crates/workbench/src/signed/*) continue ;;
      crates/workbench/src/private_file.rs) continue ;;
      crates/contract/src/probe.rs | crates/update/src/*) continue ;;
      crates/editor/src/save.rs | crates/editor/src/save/* | crates/editor/src/kept.rs) continue ;;
      crates/agent_link/src/switch.rs | crates/ide_link/src/lock.rs | crates/local_link/src/entry.rs | crates/local_link/src/os.rs) continue ;;
      crates/frame/src/window/keep.rs | crates/file_tree/src/ops.rs) continue ;;
      crates/terminal/src/host/mark.rs) continue ;;
      crates/claude_code/src/threads/store.rs | crates/claude_code/src/threads/images.rs | crates/claude_code/src/forget.rs) continue ;;
      crates/editor/src/os.rs) pat=$editor_os ;;
      crates/terminal/src/host.rs | crates/terminal/src/os/windows.rs | crates/frame/src/window.rs) pat=$no_remove ;;
    esac
    while IFS= read -r hit; do
      fail 18 "$f:${hit%%:*}: file-writing call outside the allow-list (AR-22)"
    done < <(awk '/#\[cfg\(test\)\]/ { exit } !/^[[:space:]]*\/\// { print NR ":" $0 }' "$f" | grep -E "$pat")
  done < <(find crates components -path '*/src/*' -name '*.rs' ! -name '*_tests.rs' 2>/dev/null | sort)
}

# `src_hits <regex> <dir>...`: `file:line` of each code line (comment lines skipped, tests excluded as MC-6 counts them)
# under the given source folders that matches the extended regex; a missing folder has none.
src_hits() {
  local re=$1 f
  shift
  while IFS= read -r f; do
    awk -v re="$re" '/#\[cfg\(test\)\]/ { exit } /^[[:space:]]*\/\// { next } $0 ~ re { print FILENAME ":" NR }' "$f"
  done < <(find "$@" -name '*.rs' ! -name '*_tests.rs' 2>/dev/null | sort)
}

# MC-20 (AR-27): `ClaudeHome::from_env` is named outside crates/claude_code only in components/claude/src/lib.rs
# and nowhere under crates/app/tests; the two crates' sources read no process environment.
mc20() {
  local hit
  while IFS= read -r hit; do
    [[ "${hit%%:*}" == components/claude/src/lib.rs ]] || fail 20 "$hit: ClaudeHome::from_env named outside components/claude/src/lib.rs (AR-27)"
  done < <(src_hits 'ClaudeHome::from_env' crates/*/src components/*/src | grep -v '^crates/claude_code/')
  while IFS= read -r hit; do
    fail 20 "$(echo "$hit" | cut -d: -f1,2): ClaudeHome::from_env in an app test (AR-27)"
  done < <(grep -rnE 'ClaudeHome::from_env' crates/app/tests 2>/dev/null | grep -vE '^[^:]+:[0-9]+:\s*//')
  while IFS= read -r hit; do
    fail 20 "$hit: reads the process environment (AR-27)"
  done < <(src_hits 'env::(var|var_os|vars|home_dir)|std::env' crates/claude_code/src crates/codex/src crates/agent_sessions/src components/claude/src)
}

# MC-21 (AR-28): no network and no process in the two crates' sources.
mc21() {
  local hit
  while IFS= read -r hit; do
    fail 21 "$hit: network or process (AR-28)"
  done < <(src_hits 'std::net|TcpStream|TcpListener|UdpSocket|process::Command|Command::new' crates/claude_code/src crates/codex/src crates/agent_sessions/src components/claude/src)
}

# MC-29 (AR-30): `command -v` and `split_paths(` in code lines under crates/*/src and components/*/src
# only in crates/terminal/src/lookup.rs and os.rs / os/: one look-up for a program in the tree.
mc29() {
  local hit
  while IFS= read -r hit; do
    case "${hit%%:*}" in
      crates/terminal/src/lookup.rs | crates/terminal/src/os.rs | crates/terminal/src/os/*) ;;
      *) fail 29 "$hit: looks for a program outside terminal::lookup and terminal::os (AR-30)" ;;
    esac
  done < <(src_hits 'command -v|split_paths[(]' crates/*/src components/*/src)
  while IFS= read -r hit; do
    fail 29 "$hit: names a provider program or retained format outside a provider edge"
  done < <(src_hits '"(claude|claude-code|codex|session_index[.]jsonl|rollout-|session_meta|history_mode)"' \
    crates/agent_sessions/src crates/file_tree/src crates/frame/src crates/terminal/src)
}

# MC-22 (AR-26, AR-29): the writing names appear in claude_code only in the thread store's files; the removing
# names also in forget.rs; the component's sources name none.
mc22() {
  local writers='fs::write|File::create|File::options|OpenOptions|fs::rename|fs::copy|create_new|create_dir'
  local removers='remove_file|remove_dir'
  local hit
  while IFS= read -r hit; do
    case "${hit%%:*}" in
      crates/claude_code/src/threads/store.rs | crates/claude_code/src/threads/images.rs) ;;
      *) fail 22 "$hit: writes outside threads/store.rs and threads/images.rs (AR-26)" ;;
    esac
  done < <(src_hits "$writers" crates/claude_code/src)
  while IFS= read -r hit; do
    case "${hit%%:*}" in
      crates/claude_code/src/threads/store.rs | crates/claude_code/src/threads/images.rs | crates/claude_code/src/forget.rs) ;;
      *) fail 22 "$hit: removes outside threads/ and forget.rs (AR-26)" ;;
    esac
  done < <(src_hits "$removers" crates/claude_code/src)
  while IFS= read -r hit; do
    fail 22 "$hit: writes or removes outside a provider store (AR-26)"
  done < <(src_hits "$writers|$removers" crates/agent_sessions/src crates/codex/src components/claude/src)
  while IFS= read -r hit; do
    fail 22 "$hit: uses a writable filesystem operation in the Codex adapter (AR-26)"
  done < <(src_hits 'OFlags::(WRONLY|RDWR|APPEND|TRUNC|CREAT)|unlinkat|renameat|mkdirat' crates/codex/src)
}

# MC-23: headless provider tests use fixtures rather than running the provider.
mc23() {
  local hit
  while IFS= read -r hit; do
    fail 23 "$hit: provider test launches a real assistant"
  done < <(src_hits 'Command::new[[:space:]]*[(][[:space:]]*"([^"]*/)?(claude|codex)"' \
    crates/claude_code/tests crates/codex/tests crates/agent_sessions/tests crates/app/tests/mixed_sessions.rs)
}

mc8() {
  local list
  if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    list=$(git ls-files -co --exclude-standard)
  else
    list=$(find . -type f ! -path './target/*' ! -path './.git/*' | sed 's|^\./||')
  fi
  list=$(echo "$list" | grep -vE '^(Cargo\.lock|tools/checks/architecture\.sh)$')
  local hits
  hits=$(echo "$list" | tr '\n' '\0' | xargs -0 grep -noIE '/(home|Users)/[A-Za-z0-9_.-]+' 2>/dev/null |
    grep -vE '/(home|Users)/(rc|ann|anna)\b')
  [[ -z "$hits" ]] || while IFS= read -r hit; do fail 8 "$hit: machine path"; done <<<"$hits"
  hits=$(echo "$list" | tr '\n' '\0' | xargs -0 grep -nIE '[A-Za-z]:\\+Users\\+[A-Za-z0-9_.-]+' 2>/dev/null)
  [[ -z "$hits" ]] || while IFS= read -r hit; do fail 8 "$hit: machine path"; done <<<"$hits"
  hits=$(echo "$list" | tr '\n' '\0' | xargs -0 grep -nIE '\b(10\.[0-9]{1,3}|192\.168|172\.(1[6-9]|2[0-9]|3[01]))\.[0-9]{1,3}\.[0-9]{1,3}\b' 2>/dev/null)
  [[ -z "$hits" ]] || while IFS= read -r hit; do fail 8 "$hit: private IP address"; done <<<"$hits"
}

# MC-12: the folder name `.side` is named only by the store (AR-18); its files are reached and the installation key is
# named only by `signed`, and only the frame's question asks and answers; tests are not counted.
mc12() {
  local f hit
  while IFS= read -r f; do
    case "$f" in
      crates/workbench/src/side.rs | crates/workbench/src/side/*) continue ;;
    esac
    while IFS= read -r hit; do
      fail 12 "$f:${hit%%:*}: \".side\" named outside workbench::side"
    done < <(awk '/#\[cfg\(test\)\]/ { exit } index($0, "\".side\"") { print NR ":" $0 }' "$f")
  done < <(find crates components -path '*/src/*' -name '*.rs' ! -name '*_tests.rs' | sort)
  local door='side::(read|write|entries)[(]|installation-key'
  while IFS= read -r hit; do
    case "$hit" in
      crates/workbench/src/signed.rs:* | crates/workbench/src/signed/*) continue ;;
    esac
    fail 12 "$hit: a file of the project settings or the installation key reached past workbench::signed"
  done < <(src_hits "$door" crates components)
  while IFS= read -r hit; do
    case "$hit" in
      crates/workbench/src/side.rs:* | crates/workbench/src/side/* | crates/workbench/src/signed.rs:* | crates/workbench/src/signed/*) continue ;;
    esac
    fail 12 "$hit: a write past the signing"
  done < <(src_hits 'write_sealed[(]' crates components)
  while IFS= read -r hit; do
    case "$hit" in
      # keep.rs only names the file in an error.
      crates/workbench/src/signed.rs:* | crates/workbench/src/signed/* | crates/frame/src/window/keep.rs:*) continue ;;
    esac
    fail 12 "$hit: the path of a project settings file taken past workbench::signed"
  done < <(src_hits 'side::file[(]' crates components)
  while IFS= read -r hit; do
    [[ $hit == crates/frame/src/window/arrived.rs:* || $hit == crates/*/tests/* ]] && continue
    fail 12 "$hit: what arrived is looked at or answered outside the frame's question"
  done < <(src_hits 'signed::(check|look|answer)([^a-z_]|$)' crates components)
}

# MC-13: no code names a version-control ignore file (the app writes none), but the table of file types with icons,
# which reads and writes nothing.
mc13() {
  local f hit
  while IFS= read -r f; do
    [[ $f == crates/file_tree/src/file_type.rs ]] && continue
    while IFS= read -r hit; do
      fail 13 "$f:${hit%%:*}: names an ignore file"
    done < <(awk '/#\[cfg\(test\)\]/ { exit } /gitignore|\.ignore|hgignore|info\/exclude/ { print NR ":" $0 }' "$f")
  done < <(find crates components -path '*/src/*' -name '*.rs' ! -name '*_tests.rs' 2>/dev/null | sort)
}

# MC-14 (AR-21): `check_folder` is named in crates/frame/src only by window/open_folder.rs and recent/checks.rs, and
# recent/checks.rs names neither of GPUI's background pools.
mc14() {
  local hit
  while IFS= read -r hit; do
    case "$hit" in
      crates/frame/src/window/open_folder.rs:* | crates/frame/src/recent/checks.rs:*) continue ;;
    esac
    fail 14 "$(echo "$hit" | cut -d: -f1,2): check_folder named outside window/open_folder.rs and recent/checks.rs (AR-21)"
  done < <(grep -rnw 'check_folder' crates/frame/src | grep -vE '^[^:]+:[0-9]+:\s*//')
  while IFS= read -r hit; do
    fail 14 "$(echo "$hit" | cut -d: -f1,2): recent/checks.rs names a background pool (AR-21)"
  done < <(grep -nHE 'background_spawn|background_executor' crates/frame/src/recent/checks.rs)
}

# MC-11 (same-change check, AR-15): tools/checks/versions (`contract <VERSION> <hash of crates/contract/src>`,
# `terminal-protocol <PROTOCOL> <hash>`) must be what record-versions.sh would record now; the line
# `Contract version:` of docs/COMPONENTS.md and the sample's `written_for` must equal `contract::VERSION`.
mc11() {
  local current line version skill=docs/COMPONENTS.md manifest sample written
  current=$(tools/checks/record-versions.sh --print) || { fail 11 "tools/checks/record-versions.sh --print failed"; return; }
  for line in contract:crates/contract/src terminal-protocol:crates/terminal/src/protocol.rs; do
    grep -qxF "$(grep "^${line%%:*} " <<<"$current")" tools/checks/versions 2>/dev/null ||
      fail 11 "${line#*:}:1: changed without tools/checks/record-versions.sh (raise the version if an existing component must react to it, then re-record)"
  done
  version=$(sed -n 's/^pub const VERSION: u32 = \([0-9]*\);.*/\1/p' crates/contract/src/lib.rs)
  [[ "$(sed -n 's/^Contract version: //p' "$skill")" == "$version" ]] ||
    fail 11 "$skill:1: the line 'Contract version:' differs from contract::VERSION ($version); update the guide, then run tools/checks/record-versions.sh"
  # The sample is the package `sample-component`, wherever its folder is; its `written_for` is the number itself, so a
  # raised VERSION is a visible edit of the sample (AR-15).
  manifest=$(grep -lx 'name = "sample-component"' components/*/Cargo.toml | head -n1)
  [[ -n "$manifest" ]] || { fail 11 "components/*/Cargo.toml:1: no package sample-component"; return; }
  sample="$(dirname "$manifest")/src/lib.rs"
  written=$(sed -n 's/^ *written_for: \(.*\),$/\1/p' "$sample")
  [[ "$written" == "$version" ]] ||
    fail 11 "$sample:1: written_for ($written) is not the number of contract::VERSION ($version); update the sample, then run tools/checks/record-versions.sh"
}

# Sets DEPS to the names of the normal dependencies the manifest $1 declares (one per line), read from the manifest itself:
# the rule is about what a crate declares, whether or not the lock file is current. A dependency line is `name.workspace
# = true` or `name = { ... }` (a dependency written under any header but a dev- or build-dependency one counts).
DEPS=
direct_deps() {
  DEPS=$(awk '
    /^\[/ { sect = $0; table = ""
      if (sect ~ /dev-dependencies|build-dependencies/) { skip = 1; next }
      skip = 0
      if (match($0, /dependencies\.[A-Za-z0-9_-]+\]/)) { table = substr($0, RSTART + 13, RLENGTH - 14); print table }
      next }
    skip { next }
    /^(version|edition|rust-version|publish|license|authors|description)\./ { next }
    /^[A-Za-z0-9_-]+\.workspace *= *true/ || /^[A-Za-z0-9_-]+ *= *\{/ || (sect ~ /^\[(target\.[^]]*\.)?dependencies\]$/ && /^[A-Za-z0-9_-]+ *=/) {
      name = $1; sub(/[ .=].*/, "", name); print name }
  ' "$1" | sort -u)
}

# The package names of the workspace crates under crates/.
workspace_crates() {
  local manifest
  for manifest in crates/*/Cargo.toml; do package_name "$manifest"; done
}

# MC-9: a deny list. A component's direct dependencies include no component, `frame`, `simple-ide` or
# `component_set`; a points crate depends on `contract` only; `frame` depends on no component or points crate and its
# source names no component id or component crate; `contract` and `theme` depend on no workspace crate; every
# `*-component` dependency of `simple-ide` is in COMPONENTS; `test-support` of any crate that has it is enabled only in
# simple-ide's `[dev-dependencies]`; the root members name no component, only globs.
mc9() {
  local manifest p name dep ids id hit lib
  for manifest in components/*/Cargo.toml; do
    [[ -f "$manifest" ]] || continue
    p=$(package_name "$manifest")
    direct_deps "$manifest"
    for dep in $DEPS; do
      [[ "$dep" == *-component || "$dep" == frame || "$dep" == simple-ide || "$dep" == component_set ]] &&
        fail 9 "$manifest:1: component $p depends on $dep"
    done
  done
  for manifest in components/*/points/Cargo.toml; do
    [[ -f "$manifest" ]] || continue
    p=$(package_name "$manifest")
    direct_deps "$manifest"
    for dep in $DEPS; do
      [[ "$dep" == contract ]] || fail 9 "$manifest:1: points crate $p depends on $dep, not on contract only"
    done
  done
  direct_deps crates/frame/Cargo.toml
  for dep in $DEPS; do
    [[ "$dep" == *-component || "$dep" == *-points ]] && fail 9 "crates/frame/Cargo.toml:1: frame depends on $dep"
  done
  for p in contract theme; do
    direct_deps "crates/$p/Cargo.toml"
    for dep in $DEPS; do
      [[ " $(workspace_crates | tr '\n' ' ') $(component_packages | tr '\n' ' ') " == *" $dep "* ]] &&
        fail 9 "crates/$p/Cargo.toml:1: $p depends on the workspace crate $dep"
    done
  done
  # A component's id is its folder's name or the `id: "..."` of its descriptor; the frame's source holds neither as a
  # string, nor a component crate's name (a comment may name them).
  ids=$({ for manifest in components/*/Cargo.toml; do basename "$(dirname "$manifest")"; done
    grep -rhoE '^\s*id: "[^"]+"' components/*/src --include=*.rs 2>/dev/null | sed -E 's/.*"([^"]+)"/\1/'; } | sort -u)
  for id in $ids; do
    while IFS= read -r hit; do
      fail 9 "$(echo "$hit" | cut -d: -f1,2): the frame names the component id \"$id\""
    done < <(grep -rnF "\"$id\"" crates/frame/src --include=*.rs | grep -vE '^[^:]+:[0-9]+:\s*//')
  done
  for p in $(component_packages); do
    while IFS= read -r hit; do
      fail 9 "$(echo "$hit" | cut -d: -f1,2): the frame names the component crate $p"
    done < <(grep -rnE "(^|[^A-Za-z0-9_-])(${p}|${p//-/_})([^A-Za-z0-9_-]|$)" crates/frame/src --include=*.rs | grep -vE '^[^:]+:[0-9]+:\s*//')
  done
  # The generic contract::Terminals port is frame-owned. Terminal's implementation types are still a breach.
  local terminal_types='(^|[^A-Za-z0-9_])(TerminalView|Terminals|TERMINAL)([^A-Za-z0-9_]|$)|items::terminal|(^|[^A-Za-z0-9_])terminal::'
  while IFS= read -r hit; do
    fail 9 "$(echo "$hit" | cut -d: -f1,2): names a terminal type outside the component (AR-9)"
  done < <(grep -rnE "$terminal_types" crates/frame/src --include='*.rs' | grep -vE '^[^:]+:[0-9]+:\s*//' \
    | sed -E -e ':again' -e 's/(^|[^A-Za-z0-9_])contract::Terminals([^A-Za-z0-9_]|$)/\1\2/' -e 't again' \
    | grep -E "$terminal_types")
  # Every `*-component` dependency of simple-ide is in the composition list.
  while read -r name; do
    lib=${name//-/_}
    grep -qE "(^|[^A-Za-z0-9_])${lib}::" <<<"$(grep -vE '^\s*//' crates/app/src/lib.rs)" ||
      fail 9 "crates/app/Cargo.toml:1: $name is a dependency of simple-ide but no COMPONENTS entry names it"
  done < <(awk '/^\[/ { sect = $0 } sect == "[dependencies]" && /^[a-z0-9_-]+-component *=/ { print $1 }' crates/app/Cargo.toml)
  mc9_test_support
  # The root members name a glob, never a component's folder.
  while IFS= read -r hit; do
    fail 9 "Cargo.toml:${hit%%:*}: the workspace members name a component's folder: $(echo "$hit" | cut -d: -f2- | tr -d ' ')"
  done < <(awk '/^members *=/ { in_members = 1 } in_members && /"components\/[^"*]+"/ { print NR ":" $0 } in_members && /\]/ { in_members = 0 }' Cargo.toml)
}

# `test-support` of any crate that has the feature on a dependency line of any manifest but simple-ide's
# `[dev-dependencies]`, or forwarded by a feature; a crate's own `test-support` may forward that of a crate below it.
mc9_test_support() {
  local manifest names
  names="frame $(component_packages | tr '\n' ' ')"
  for manifest in crates/*/Cargo.toml; do
    grep -qE '^test-support *=' "$manifest" && names+=" $(package_name "$manifest")"
  done
  for manifest in Cargo.toml crates/*/Cargo.toml components/*/Cargo.toml components/*/points/Cargo.toml; do
    [[ -f "$manifest" ]] || continue
    while IFS= read -r hit; do fail 9 "$hit"; done < <(awk -v names="$names" -v app="$([[ "$manifest" == crates/app/Cargo.toml ]] && echo 1 || echo 0)" -v file="$manifest" '
      BEGIN { n = split(names, list, " "); for (i = 1; i <= n; i++) named[list[i]] = 1 }
      /^\[/ { sect = $0; table = ""
        if (match($0, /dependencies\.[A-Za-z0-9_-]+\]/)) table = substr($0, RSTART + 13, RLENGTH - 14) }
      {
        dependency_section = sect ~ /dependencies/
        feature_line = sect == "[features]" && /(frame|-component)\/test-support/
        key = $1; sub(/[ =].*/, "", key)
        names_it = (table != "" && (table in named)) || (key in named)
        if (sect == "[features]" && key != "test-support" && !feature_line)
          for (name in named) if (index($0, "\"" name "/test-support\"")) print file ":" NR ": the feature " key " forwards test-support of " name
        if (feature_line && !app) print file ":" NR ": a feature forwards test-support of the frame or a component"
        if (dependency_section && /test-support/ && names_it && !(app && sect == "[dev-dependencies]"))
          print file ":" NR ": test-support of " (table != "" ? table : key) " outside simple-ide dev-dependencies"
      }' "$manifest")
  done
}

# MC-10: every package that depends on `gpui-kit` has `[lib] test = false, doctest = false` and
# every `[[bin]]` `test = false`. The app permits explicit `app` and `pictures` targets and the standalone
# headless `tests/mixed_sessions.rs` target. No `#[cfg(test)]` in simple-ide's src.
mc10() {
  local manifest dir out bins f name hit
  for manifest in Cargo.toml crates/*/Cargo.toml components/*/Cargo.toml components/*/points/Cargo.toml; do
    [[ -f "$manifest" ]] || continue
    dir=$(dirname "$manifest")
    out=$(awk '
      /^\[/ { sect = $0; if (sect == "[[bin]]") bin++ }
      sect == "[lib]" && /^test *= *false/ { libtest = 1 }
      sect == "[lib]" && /^doctest *= *false/ { libdoc = 1 }
      sect == "[[bin]]" && /^test *= *false/ { bintest++ }
      sect == "[[test]]" && /^name *=/ { gsub(/.*= *"|".*/, ""); print "TEST " $0 }
      /^gpui-kit/ && sect != "[workspace.dependencies]" { gpui = 1 }
      END { print "GPUI " gpui + 0; print "LIB " libtest + 0 " " libdoc + 0; print "BIN " bin + 0 " " bintest + 0 }
    ' "$manifest")
    while read -r _ name; do
      [[ "$manifest" == crates/app/Cargo.toml && ( "$name" == app || "$name" == pictures ) ]] ||
        fail 10 "$manifest:1: [[test]] $name is not app or pictures of simple-ide"
    done < <(echo "$out" | grep '^TEST ')
    [[ "$out" == *"GPUI 1"* ]] || continue
    [[ "$out" == *"LIB 1 1"* ]] || fail 10 "$manifest:1: [lib] needs test = false and doctest = false (a GPUI crate)"
    bins=$(echo "$out" | sed -n 's/^BIN //p')
    [[ "${bins% *}" == "${bins#* }" ]] || fail 10 "$manifest:1: every [[bin]] needs test = false (a GPUI crate)"
    for f in examples benches; do
      [[ ! -e "$dir/$f" ]] || fail 10 "$dir/$f:1: a GPUI crate has no $f"
    done
    [[ "$manifest" == crates/app/Cargo.toml || ! -e "$dir/tests" ]] || fail 10 "$dir/tests:1: a GPUI crate has no test targets"
  done
  for f in $(find crates/app/tests -maxdepth 1 -name '*.rs' 2>/dev/null | sort); do
    case "$f" in
      crates/app/tests/app.rs | crates/app/tests/pictures.rs | crates/app/tests/mixed_sessions.rs) ;;
      *) fail 10 "$f:1: test file other than app.rs, pictures.rs, mixed_sessions.rs" ;;
    esac
  done
  while IFS= read -r hit; do
    fail 10 "$(echo "$hit" | cut -d: -f1,2): #[cfg(test)] in simple-ide's src"
  done < <(grep -rn '#\[cfg(test)\]' crates/app/src)
}

# MC-32: what a match is stands in `editor::find` alone; the kit's own search is not used.
mc32() {
  local hit
  while IFS= read -r hit; do
    fail 32 "$hit: uses the kit's own search"
  done < <(src_hits 'search_session|set_search_query|set_search_whole_word|open_search|next_search_match|previous_search_match|replace_all_search_matches|replace_current_search_match|close_search|set_search_replace_mode|set_search_match_background|set_current_search_match_background' \
    components/*/src)
  while IFS= read -r hit; do
    case "${hit%%:*}" in
      # reach.rs: a constant pattern of combining marks, no match of a query.
      crates/editor/src/find.rs | crates/editor/src/find/* | crates/editor/src/highlight/* | \
        crates/editor/src/large/thread/reach.rs) ;;
      *) fail 32 "$hit: builds a matcher outside editor::find" ;;
    esac
  done < <(src_hits 'RegexBuilder|Regex::new|RegexSet' crates/editor/src)
}

# MC-31 (AR-11): the changed gpui-base is the one built. Cargo only warns about a patch it does not use.
mc31() {
  local line section text name source url rev='' want='' kit=0 patched=0 fork=https://github.com/Dell-/gpui-kit
  while IFS=$'\t' read -r line section text; do
    if [[ $section != '[patch.crates-io]' || $text != gpui-base[\ =]* ]]; then
      fail 31 "Cargo.toml:$line: only gpui-base of crates.io is patched"
      continue
    fi
    patched=1
    url='' rev=''
    [[ $text =~ [\{,\ ]git\ *=\ *\"([^\"]+)\" ]] && url=${BASH_REMATCH[1]}
    [[ $text =~ [\{,\ ]rev\ *=\ *\"([0-9a-f]{40})\" ]] && rev=${BASH_REMATCH[1]}
    if [[ -n $url && $url != "$fork" ]]; then
      fail 31 "Cargo.toml:$line: gpui-base comes from $url, not our fork $fork"
    elif [[ -n $url && -n $rev ]]; then
      want="git+$url?rev=$rev#$rev"
    else
      fail 31 "Cargo.toml:$line: the patch of gpui-base needs git and a rev of 40 hex digits"
    fi
  done < <(awk '/^\[/ { section = $0; next }
    section ~ /^\[patch/ && !/^[ \t]*(#|$)/ { print NR "\t" section "\t" $0 }' Cargo.toml)
  ((patched)) || fail 31 "Cargo.toml:1: no [patch.crates-io] of gpui-base"
  while read -r line name source; do
    case $name in
      '[unused]') fail 31 "Cargo.lock:$line: an unused patch: the build takes the official crate" ;;
      gpui-base)
        kit=$((kit + 1))
        [[ -z $want || $source == "$want" ]] || fail 31 "Cargo.lock:$line: gpui-base comes from $source, not the patch"
        ;;
      *) [[ $source != git+* ]] || fail 31 "Cargo.lock:$line: $name comes from git; only gpui-base does" ;;
    esac
  done < <(awk 'function flush() { if (name != "") print at, name, source; name = ""; source = "-" }
    /^\[/ { flush(); package = ($0 == "[[package]]") }
    $0 == "[[patch.unused]]" { print NR, "[unused]", "-" }
    package && /^name = / { name = $3; at = NR }
    package && /^source = / { source = $3; at = NR }
    END { flush() }' Cargo.lock | tr -d '"')
  ((kit == 1)) || fail 31 "Cargo.lock:1: $kit packages named gpui-base, not one"
}

# MC-33: a build that starts the terminals' host needs its helper, which an old app does
# not install: a manifest in tools/install/kept/ keeps such an app on the last build without one.
mc33() {
  local kept=(tools/install/kept/*.manifest) hit
  [[ ! -e ${kept[0]} ]] || return 0
  while IFS= read -r hit; do
    fail 33 "$(echo "$hit" | cut -d: -f1,2): HostLink::start with no manifest in tools/install/kept/"
  done < <(grep -rnE '(^|[^A-Za-z0-9_])HostLink::start([^A-Za-z0-9_]|$)' components/*/src crates/*/src --include='*.rs' |
    grep -vE '^[^:]+:[0-9]+:\s*//|^crates/terminal/src/link\.rs:')
}

# MC-35: the kit's own menu of a text is not used, and
# every editor has a menu of ours in its place.
mc35() {
  local hit
  while IFS= read -r hit; do
    fail 35 "$hit: uses the kit's own menu entries; write the agreed ones out"
  done < <(src_hits 'default_context_menu|spelling_context_menu|GoToDefinition|ToggleCodeActions' components/*/src crates/*/src)
  while IFS= read -r hit; do
    grep -q '\.context_menu(' "${hit%%:*}" || fail 35 "$hit: an editor with the kit's own menu; give it a context_menu"
  done < <(src_hits '(^|[^A-Za-z0-9_])(Editor|Textarea)::new[(]' components/*/src crates/*/src)
}

# MC-36 (AR-31): Git is started in one place, which switches off what a repository can name to be run.
mc36() {
  local hit
  while IFS= read -r hit; do
    [[ "${hit%%:*}" == crates/git/src/command.rs ]] || fail 36 "$hit: starts git outside crates/git/src/command.rs (AR-31)"
  done < <(src_hits 'Command::new[(]"git([.]exe)?"' components/*/src crates/*/src)
}

# MC-37: only the Terminal starts a host, with what the host's own component says to run; another start, or a Terminal
# that knew the helper's name, would run shells no switch governs.
mc37() {
  local terminal host hit
  terminal=$(dirname "$(grep -lx 'name = "terminal-component"' components/*/Cargo.toml | head -n1)")
  host=$(dirname "$(grep -lx 'name = "terminal-host-component"' components/*/Cargo.toml | head -n1)")
  while IFS= read -r hit; do
    [[ "$hit" != "$terminal"/* ]] || continue
    fail 37 "$hit: starts a terminals' host outside the Terminal"
  done < <(src_hits 'host::spawn([^A-Za-z0-9_]|$)' components/*/src)
  while IFS= read -r hit; do
    [[ "$hit" != "$host"/* ]] || continue
    fail 37 "$hit: names the host's helper outside its component"
  done < <(src_hits 'host::HELPER_NAME([^A-Za-z0-9_]|$)' components/*/src)
}

# MC-38: one place joins the components file and its format : a second reader would differ from the launch.
mc38() {
  local hit
  while IFS= read -r hit; do
    [[ "${hit%%:*}" == crates/frame/src/choices.rs ]] ||
      fail 38 "$(echo "$hit" | cut -d: -f1,2): the components file and its format are joined in choices.rs only"
  done < <(grep -rnE 'components_file::(\{[^}]*)?\b(read|change)\b|component_set::(\{[^}]*)?\bsettings\b' \
    crates/frame/src crates/app/src --include=*.rs | grep -vE '^[^:]+:[0-9]+:\s*//')
}

# MC-39: a window record is written and removed by the two modules that follow who holds its processes.
mc39() {
  local hit
  while IFS= read -r hit; do
    [[ "${hit%%:*}" == crates/frame/src/window/@(own_record|come_back).rs ]] ||
      fail 39 "$hit: writes or removes a window record outside own_record.rs and come_back.rs"
  done < <(src_hits '(^|[^A-Za-z0-9_])record::(write|remove)[(]' crates/frame/src)
}

RULES=(mc1_deps mc1_names mc2 mc3 mc6 mc8 mc9 mc10 mc11 mc12 mc13 mc14 mc15 mc17 mc18 mc19 mc20 mc21 mc22 mc23 mc24 mc25
  mc26 mc27 mc28 mc29 mc30 mc31 mc32 mc33 mc34 mc35 mc36 mc37 mc38 mc39)
# `architecture.sh mc9 mc20` runs only those rules; no argument runs all.
(($#)) || set -- "${RULES[@]}"
for rule in "$@"; do
  [[ " ${RULES[*]} " == *" $rule "* ]] || { echo "architecture.sh: no rule $rule" >&2; exit 64; }
done
for rule in "$@"; do "$rule"; done
((failed)) && exit 1
echo "architecture checks: ok"
