#!/usr/bin/env bash
# Records `tools/checks/versions` (MC-11): `contract <VERSION> <hash of crates/contract/src>` and
# `terminal-protocol <PROTOCOL> <hash of crates/terminal/src/protocol.rs>`.
# `--print` writes the lines to stdout and records nothing (MC-11 compares them with the file).
# Run it after any change of crates/contract/src (raise VERSION first if an existing component must react to it, and
# change docs/COMPONENTS.md and the sample with it, AR-15) or of protocol.rs (raise PROTOCOL first if incompatible).
set -euo pipefail
cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/../.."

protocol=crates/terminal/src/protocol.rs
number=$(sed -n 's/^pub const PROTOCOL: u32 = \([0-9]*\);.*/\1/p' "$protocol")
[[ -n "$number" ]] || { echo "record-versions.sh: no PROTOCOL constant in $protocol" >&2; exit 1; }
hash=$(sha256sum "$protocol" | cut -d' ' -f1)

# The hash of a folder: the hash of the sorted `sha256sum` lines of its files.
folder_hash() { find "$1" -type f | LC_ALL=C sort | xargs sha256sum | sha256sum | cut -d' ' -f1; }
contract=crates/contract/src
version=$(sed -n 's/^pub const VERSION: u32 = \([0-9]*\);.*/\1/p' "$contract/lib.rs")
[[ -n "$version" ]] || { echo "record-versions.sh: no VERSION constant in $contract/lib.rs" >&2; exit 1; }
lines="contract $version $(folder_hash "$contract")
terminal-protocol $number $hash"
if [[ "${1:-}" == --print ]]; then
  echo "$lines"
else
  echo "$lines" >tools/checks/versions
fi
