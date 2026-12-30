#!/usr/bin/env bash
# Installs, updates (the same call) or uninstalls simple-ide for the current user; no root.
#   tools/install/linux.sh              build the release binary and install it
#   tools/install/linux.sh --no-build   install the existing target/release/simple-ide
#   tools/install/linux.sh --uninstall  remove exactly what the install made
#   tools/install/linux.sh --publish [--no-build] [--notes <file>]
#                                       put the build into the updates folder (a running app offers it); the
#                                       installed copy is not touched; <file> holds one note per line. With a manifest
#                                       in tools/install/kept/ the build's manifest goes under the second name, which only
#                                       an app that installs helpers reads
# Installs: $XDG_DATA_HOME/simple-ide/simple-ide (default ~/.local/share) with the helpers that tools/install/helpers
# lists, its manifest and updates/, a link ~/.local/bin/simple-ide, the desktop entry in applications/ and the icon in
# icons/hicolor/scalable/apps/.
# The system must have: a Vulkan driver (the GPU renderer is wgpu), a Wayland or X11 session, fontconfig with a
# monospace font, libxkbcommon (and libxkbcommon-x11 on X11). Building needs the Rust toolchain from rust-toolchain.toml.
set -euo pipefail

mode=install
build=1
notes=
while [[ $# -gt 0 ]]; do
  case "$1" in
    --no-build) build=0 ;;
    --uninstall) mode=uninstall ;;
    --publish) mode=publish ;;
    --notes) [[ $# -ge 2 ]] || { echo "--notes needs a file" >&2; exit 2; }; notes=$2; shift ;;
    *) echo "usage: $0 [--no-build | --uninstall | --publish [--no-build] [--notes <file>]]" >&2; exit 2 ;;
  esac
  shift
done
[[ -z "$notes" || "$mode" == publish ]] || { echo "--notes only goes with --publish" >&2; exit 2; }
# Before anything is copied: a build without its manifest would stay in updates/.
[[ -z "$notes" || -r "$notes" ]] || { echo "cannot read $notes" >&2; exit 2; }

root=$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/../.." && pwd)
data=${XDG_DATA_HOME:-$HOME/.local/share}
app_dir=$data/simple-ide
binary=$app_dir/simple-ide
link=$HOME/.local/bin/simple-ide
desktop=$data/applications/simple-ide.desktop
icon=$data/icons/hicolor/scalable/apps/simple-ide.svg
# shellcheck source=read-helpers.sh
source "$root/tools/install/read-helpers.sh"
# shellcheck source=../build/components.sh
source "$root/tools/build/components.sh"

# Calls a program of the build or of the install, which must not hang the script or read its input.
ask() {
  timeout 5 "$@" </dev/null 2>/dev/null
}

# Refreshes the desktop caches when their tools exist; a failure never fails the install.
refresh_caches() {
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$data/applications" >/dev/null 2>&1 || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -f -t "$data/icons/hicolor" >/dev/null 2>&1 || true
  fi
}

# Removes one file we installed and says so only when it existed.
remove() {
  [[ -e "$1" || -L "$1" ]] || return 0
  rm -f "$1"
  echo "removed $1"
}

uninstall() {
  local names name
  read_helpers
  # A later build may have brought a helper the list here does not have; only a name of the pattern is removed.
  names=$(cat "$app_dir/manifest" "$app_dir/manifest.previous" 2>/dev/null |
    sed -n 's/^helper = \([^ ]*\) .*/\1/p' | LC_ALL=C grep -xE "$helper_pattern") || true
  for name in "${helpers[@]}" $names; do
    remove "$app_dir/$name"
    remove "$app_dir/$name.previous"
  done
  remove "$binary"
  remove "$app_dir/manifest"
  remove "$app_dir/simple-ide.previous"
  remove "$app_dir/manifest.previous"
  # The folders the app and the install make go whole, foreign files in them too; $app_dir itself stays while it holds anything else.
  local dir
  for dir in updates restarts; do
    [[ -d "$app_dir/$dir" ]] || continue
    rm -rf "${app_dir:?}/$dir"
    echo "removed $app_dir/$dir"
  done
  rmdir "$app_dir" 2>/dev/null || true
  # Only a link that points to our binary is ours.
  if [[ -L "$link" && "$(readlink "$link")" == "$binary" ]]; then
    remove "$link"
  fi
  remove "$desktop"
  remove "$icon"
  refresh_caches
}

write_icon() {
  # Lucide "square-terminal" (ISC licence, https://lucide.dev), accent on the editor background (crates/theme).
  # The licence comment sits inside <svg>: gdk-pixbuf rejects a file that does not start with it.
  cat >"$icon" <<'SVG'
<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 24 24" fill="none" stroke="#0078D4" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
<!--
  Glyph: Lucide "square-terminal" (https://lucide.dev), ISC licence.
  Copyright (c) for portions of Lucide are held by Cole Bemis 2013-2022 as part of Feather (MIT);
  all other copyright (c) for Lucide are held by Lucide Contributors 2022.
  Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby
  granted, provided that the above copyright notice and this permission notice appear in all copies.
  THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES.
-->
  <rect width="24" height="24" fill="#1F1F1F" stroke="none"/>
  <path d="m7 11 2-2-2-2"/>
  <path d="M11 13h4"/>
  <rect width="18" height="18" x="3" y="3" rx="2" ry="2"/>
</svg>
SVG
}

# Builds (unless --no-build) the chosen set of components and sets `source` to the release binary.
build_release() {
  # With --no-build the binary may come from any command, which the list says nothing about.
  [[ $build != 1 ]] || read_components "$root"
  source=${CARGO_TARGET_DIR:-$root/target}/release/simple-ide
  if [[ $build == 1 ]]; then
    # rustup puts cargo in ~/.cargo/bin, which a non-login shell may not have on PATH.
    if ! command -v cargo >/dev/null 2>&1 && [[ -x "$HOME/.cargo/bin/cargo" ]]; then
      PATH="$HOME/.cargo/bin:$PATH"
    fi
    (cd "$root" && cargo build --release --locked -p simple-ide ${component_args[@]+"${component_args[@]}"})
    echo "built $source"
  fi
  [[ -x "$source" ]] || { echo "no binary at $source (build first or drop --no-build)" >&2; exit 1; }
}

# Sets `version` from the binary: it must print "simple-ide <x.y.z>" (a binary without --version takes it for a folder).
read_version() {
  local line
  line=$(ask "$1" --version) || line=
  [[ "$line" =~ ^simple-ide\ ([0-9]+\.[0-9]+\.[0-9]+)$ ]] || { echo "the binary does not report its version: $1" >&2; exit 1; }
  version=${BASH_REMATCH[1]}
}

# Before the first write: every helper is there and of this build, and the program says what it keeps (`keeps`).
check_build() {
  local name file line
  read_helpers
  # The helper `simple-ide-<id>` is built only with the component <id>.
  built_helpers=()
  for name in "${helpers[@]}"; do
    ! builds_component "${name#simple-ide-}" || built_helpers+=("$name")
  done
  for name in ${built_helpers[@]+"${built_helpers[@]}"}; do
    file=$(dirname "$source")/$name
    [[ -x "$file" ]] || { echo "no helper at $file (build first or drop --no-build)" >&2; exit 1; }
    line=$(ask "$file" --version) || line=
    [[ "$line" == "$name $version" ]] || { echo "the helper does not report \"$name $version\": $file" >&2; exit 1; }
  done
  keeps=$(ask "$source" --keeps) || { echo "the binary does not report what it keeps: $source" >&2; exit 1; }
  if [[ -n "$keeps" ]] && LC_ALL=C grep -qvxE '[a-z0-9-]+ [0-9]+' <<<"$keeps"; then
    echo "the binary does not report what it keeps as \"<id> <number>\": $source" >&2
    exit 1
  fi
}

# Prints the manifest of format 1 of the built files: $1 is the binary's name in it, $2 the notes file
# (optional).
manifest_text() {
  local commit line helper
  echo "# simple-ide build manifest"
  echo "format = 1"
  echo "version = $version"
  if commit=$(git -C "$root" rev-parse HEAD 2>/dev/null); then echo "commit = $commit"; fi
  echo "published = $(date '+%Y-%m-%d %H:%M')"
  echo "binary = $1"
  echo "size = $(stat -c %s "$source")"
  if [[ -n "$keeps" ]]; then sed 's/^/keeps = /' <<<"$keeps"; fi
  for helper in ${built_helpers[@]+"${built_helpers[@]}"}; do
    echo "helper = $helper $(stat -c %s "$(dirname "$source")/$helper")"
  done
  if [[ -n "${2:-}" ]]; then
    while IFS= read -r line || [[ -n "$line" ]]; do
      if [[ -n "${line//[[:space:]]/}" ]]; then echo "note = $line"; fi
    done <"$2"
  fi
}

# Makes an empty file of a temporary name beside `target` and sets `staged_file` to it; put_in_place renames it there.
# A folder at the target ends the script here, before anything is kept or renamed.
stage() {
  if [[ -d "$1" && ! -L "$1" ]]; then echo "a folder is in the way: $1" >&2; exit 1; fi
  staged_file=$(mktemp "$(dirname "$1")/.$(basename "$1").XXXXXX")
  staged+=("$staged_file")
  targets+=("$1")
  trap 'rm -f "${staged[@]}"' EXIT
}

# Copies every file of the build beside its target and writes its manifest, renaming nothing, so a full disk leaves the
# installed files as they were. $1 the folder, $2 what the file names end with, $3 the manifest's path, $4 the notes.
stage_build() {
  local name
  staged=()
  targets=()
  for name in ${built_helpers[@]+"${built_helpers[@]}"} simple-ide; do
    stage "$1/$name$2"
    cp "$(dirname "$source")/$name" "$staged_file"
    chmod 755 "$staged_file"
  done
  stage "$3"
  manifest_text "simple-ide$2" "${4:-}" >"$staged_file"
  chmod 644 "$staged_file"
}

# Renames the staged files over their targets in the order they were staged, the manifest last. A running copy keeps
# its old inode; a link at a target's name is replaced.
put_in_place() {
  local i
  for i in "${!staged[@]}"; do
    mv -fT "${staged[i]}" "${targets[i]}"
  done
  trap - EXIT
}

# Keeps `file` as `previous` (a hard link by a temporary name and a rename, as the app's update does), so a failed
# restart never puts back a build older than the one replaced.
keep_previous() {
  # After a put-back both are names of one file, which `mv` refuses.
  [[ -e "$1" && ! "$1" -ef "$2" ]] || return 0
  ln -f "$1" "$2.keep.$$"
  mv -fT "$2.keep.$$" "$2"
}

# Keeps the installed file $1 as `.previous` when it is the one the installed manifest names: size $2, version line $3.
# Two builds often differ in that line only; a file that is not the named one leaves the `.previous` there is.
keep_if_named() {
  [[ -f "$1" && ! -L "$1" && "$(stat -c %s "$1")" == "$2" && "$(ask "$1" --version)" == "$3" ]] || return 0
  keep_previous "$1" "$1.previous"
}

# Keeps the installed build, the one its manifest describes, as the previous one.
keep_build() {
  local manifest=$app_dir/manifest old size name
  [[ -f "$manifest" ]] || return 0
  old=$(sed -n 's/^version = //p' "$manifest")
  keep_if_named "$binary" "$(sed -n 's/^size = //p' "$manifest")" "simple-ide $old"
  for name in "${helpers[@]}"; do
    size=$(sed -n "s/^helper = $name //p" "$manifest")
    if [[ -n "$size" ]]; then
      keep_if_named "$app_dir/$name" "$size" "$name $old"
    else
      rm -f "$app_dir/$name.previous"
    fi
  done
  keep_previous "$manifest" "$app_dir/manifest.previous"
}

is_lower() {
  [[ "$1" != "$2" && "$(printf '%s\n' "$1" "$2" | sort -V | head -n 1)" == "$1" ]]
}

# Whether the program of version $2 in folder $1 is there with the size its manifest $3 names.
has_program() {
  local program=$1/simple-ide-$2
  [[ -f "$program" && ! -L "$program" && "$(stat -c %s "$program")" == "$(sed -n 's/^size = //p' "$3")" ]]
}

# Removes the builds in $1 of versions below `version`, under either manifest name. With $2 = armed, the newest complete
# one under the first name stays: it is all an old app is still offered from this folder. Every path is made from a
# file's name and the list of helpers, never from what a manifest says.
prune() {
  local updates=$1 file old second name keep='' lower=()
  local manifest_name='^simple-ide-([0-9]+\.[0-9]+\.[0-9]+)(\.2)?\.manifest$'
  for file in "$updates"/simple-ide-*.manifest; do
    [[ ${file##*/} =~ $manifest_name ]] || continue
    old=${BASH_REMATCH[1]}
    second=${BASH_REMATCH[2]}
    is_lower "$old" "$version" || continue
    lower+=("$file")
    [[ $2 == armed && -z $second ]] || continue
    has_program "$updates" "$old" "$file" || continue
    if [[ -z $keep ]] || is_lower "$keep" "$old"; then keep=$old; fi
  done
  for file in ${lower[@]+"${lower[@]}"}; do
    [[ ${file##*/} =~ $manifest_name ]]
    old=${BASH_REMATCH[1]}
    second=${BASH_REMATCH[2]}
    [[ $old != "$keep" || -n $second ]] || continue
    rm -f "${file:?}"
    echo "removed $file"
    [[ $old != "$keep" ]] || continue
    rm -f "${updates:?}/simple-ide-${old:?}"
    for name in "${helpers[@]}"; do rm -f "${updates:?}/${name:?}-${old:?}"; done
  done
}

# Builds, writes <updates>/simple-ide-<v>, its helpers and its manifest last, then removes the builds of lower versions.
publish() {
  local source version helpers keeps
  build_release
  read_version "$source"
  check_build
  local updates=$app_dir/updates
  mkdir -p "$updates"
  # A kept manifest of any platform says a build of this tree may need its helper: old apps must not be offered it.
  local kept=("$root"/tools/install/kept/*.manifest) state=unarmed
  local manifest=$updates/simple-ide-$version.manifest other=$updates/simple-ide-$version.2.manifest
  if [[ -e ${kept[0]} ]]; then
    state=armed
    manifest=$updates/simple-ide-$version.2.manifest other=$updates/simple-ide-$version.manifest
  fi
  # Both names describe one program file, which the manifest under the other name would no longer match.
  rm -f "${other:?}"
  stage_build "$updates" "-$version" "$manifest" "$notes"
  put_in_place
  echo "published $updates/simple-ide-$version"
  prune "$updates" "$state"
}

install() {
  local source version helpers keeps name
  build_release
  read_version "$source"
  check_build

  mkdir -p "$app_dir" "$app_dir/updates" "$(dirname "$link")" "$(dirname "$desktop")" "$(dirname "$icon")"
  stage_build "$app_dir" "" "$app_dir/manifest"
  keep_build
  put_in_place
  echo "installed $binary"

  ln -sfn "$binary" "$link"
  echo "linked $link"

  # %f: the app takes one optional folder argument.
  cat >"$desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=simple-ide
Comment=A simple IDE with a file tree and a terminal
Exec=$binary %f
Icon=simple-ide
Terminal=false
Categories=Development;IDE;
StartupWMClass=simple-ide
DESKTOP
  echo "wrote $desktop"

  write_icon
  echo "wrote $icon"

  refresh_caches
  case ":$PATH:" in
    *":$HOME/.local/bin:"*) ;;
    *) echo "warning: $HOME/.local/bin is not on PATH; add it to start simple-ide from a terminal" >&2 ;;
  esac
}

"$mode"
