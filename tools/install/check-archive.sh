#!/usr/bin/env bash
# Unpacks a release's archive and checks that every file its manifest names is there and answers its version line; the
# workflow "Release" runs this on macOS and Windows.
#   tools/install/check-archive.sh <archive> <manifest>
set -euo pipefail
usage="usage: check-archive.sh <archive> <manifest>"
archive=${1:?$usage}
manifest=${2:?$usage}
version=$(sed -n 's/^version = //p' "$manifest")
helpers=$(sed -n 's/^helper = \([^ ]*\) .*/\1/p' "$manifest")
# Left where it is: the runner empties its temporary folder after the job.
unpacked=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/archive.XXXXXX")
tar -xzf "$archive" -C "$unpacked"
for name in simple-ide $helpers; do
  file=$unpacked/$name
  [[ ! -f $file.exe ]] || file+=.exe
  reported=$("$file" --version) || reported=
  [[ "$reported" == "$name $version" ]] || { echo "$archive: $name reports \"$reported\", not version $version" >&2; exit 1; }
done
