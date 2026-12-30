# shellcheck shell=bash
# Sourced by linux.sh, and the workflow that makes a release: the one reading of the list beside it.
# A helper's name becomes a path and an argument (crates/update, is_helper_name).
helper_pattern='simple-ide(-[a-z]+)+'

# Sets `helpers` to the listed names; exits 1 when the list cannot be read, names none or has a line that is no
# helper's name.
read_helpers() {
  local list=${BASH_SOURCE[0]%/*}/helpers
  [[ -r "$list" ]] || { echo "cannot read $list" >&2; exit 1; }
  # A checkout on Windows ends each line with CRLF, and the `read` of its Bash keeps the CR.
  local names
  names=$(tr -d '\r' <"$list")
  [[ -n "$names" ]] || { echo "$list: names no helper" >&2; exit 1; }
  if LC_ALL=C grep -vxE "$helper_pattern" <<<"$names" >&2 || LC_ALL=C grep -E '.{65}' <<<"$names" >&2; then
    echo "$list: not a helper's name (above)" >&2
    exit 1
  fi
  # Line by line: the Bash 3.2 of macOS has no mapfile.
  helpers=()
  local name
  while IFS= read -r name; do
    helpers+=("$name")
  done <<<"$names"
}
