#!/usr/bin/env bash
# Opens the packed "Simple IDE.app" as Finder does and checks that it runs without starting Terminal; the workflow "Release"
# runs this on macOS. Three times: new, again (the first start put a folder into the bundle, which breaks its seal), and
# with its program replaced, as an update does.
#   tools/install/check-macos-app.sh <zip> <built program>
set -euo pipefail
usage="usage: check-macos-app.sh <zip> <built program>"
zip=${1:?$usage}
built=${2:?$usage}
# Left where it is: the runner empties its temporary folder after the job. Its real path is the one `pgrep` sees.
unpacked=$(cd "$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/opened.XXXXXX")" && pwd -P)
ditto -x -k "$zip" "$unpacked"
app="$unpacked/Simple IDE.app"
program="$app/Contents/MacOS/simple-ide"
manifest="$app/Contents/MacOS/.simple-ide/manifest"
# The name of the terminals' helper begins with the program's.
running="$program( |\$)"
terminals() { pgrep -x Terminal || true; }
before=$(terminals)
[[ -z "$before" ]] || echo "Terminal runs already: this does not show whether the app opens a window in it"
fail() { echo "$zip: $1" >&2; pkill -f "$program" || true; exit 1; }

# Without its helpers the app opens and has no terminals.
# shellcheck source=tools/install/read-helpers.sh
source "$(dirname "$0")/read-helpers.sh"
read_helpers
for name in "${helpers[@]}"; do
  told=$("$app/Contents/MacOS/$name" --version) || fail "$name does not start"
  [[ "$(cut -d' ' -f2 <<<"$told")" == "$("$program" --version | cut -d' ' -f2)" ]] ||
    fail "$name is of another version: $told"
done

opens() {
  local i
  rm -f "$manifest"
  open "$app" || fail "$1: macOS does not open it"
  # The program writes this file at its start when it can update itself.
  for ((i = 0; i < 60; i++)); do
    [[ ! -s "$manifest" ]] || break
    sleep 1
  done
  ((i < 60)) || fail "$1: it did not describe itself within a minute"
  sleep 3
  pgrep -f "$running" >/dev/null || fail "$1: it ended"
  [[ "$(terminals)" == "$before" ]] || fail "$1: Terminal was started"
  pkill -f "$program"
  for ((i = 0; i < 20; i++)); do
    pgrep -f "$running" >/dev/null || break
    sleep 1
  done
  ((i < 20)) || fail "$1: it does not end"
  sleep 2
  echo "$1: ok"
}

opens "the new app"
opens "the app opened again"
cp "$built" "$program.new"
mv "$program.new" "$program"
opens "the app after an update"
