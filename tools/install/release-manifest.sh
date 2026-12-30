#!/usr/bin/env bash
# Prints the manifest that a release holds for a system without an install script (macOS, Windows); the workflow "Release"
# runs this in Bash on that system. linux.sh writes the one for Linux in the same format, which crates/update reads.
#   tools/install/release-manifest.sh <built program> <version> <file with one note per line> [<helper>...]
# A helper is named when the release's archive holds it; its file is the one beside the program, on Windows with .exe.
set -euo pipefail
usage="usage: release-manifest.sh <program> <version> <notes> [<helper>...]"
program=${1:?$usage}
version=${2:?$usage}
notes=${3:?$usage}
reported=$("$program" --version)
[[ "$reported" == "simple-ide $version" ]] || { echo "$program reports \"$reported\", not version $version" >&2; exit 1; }
keeps=$("$program" --keeps)
shift 3
helper_lines=
for name; do
  helper=$(dirname "$program")/$name
  [[ ! -f $helper.exe ]] || helper+=.exe
  reported=$("$helper" --version)
  [[ "$reported" == "$name $version" ]] || { echo "$helper reports \"$reported\", not version $version" >&2; exit 1; }
  size=$(wc -c <"$helper")
  helper_lines+="helper = $name ${size//[[:space:]]/}"$'\n'
done
commit=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse HEAD)
size=$(wc -c <"$program")
cat <<MANIFEST
# simple-ide build manifest
format = 1
version = $version
commit = $commit
published = $(date '+%Y-%m-%d %H:%M')
binary = simple-ide-$version
size = ${size//[[:space:]]/}
MANIFEST
[[ -z "$keeps" ]] || printf '%s\n' "$keeps" | sed 's/^/keeps = /'
printf '%s' "$helper_lines"
sed -n '/[^[:space:]]/s/^/note = /p' "$notes"
