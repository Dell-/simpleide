# shellcheck shell=bash
# Sourced by linux.sh, and the workflow that makes a release: the one reading of the list beside it.
# A helper's name becomes a path and an argument (crates/update, is_helper_name).
helper_pattern='simple-ide(-[a-z]+)+'

# Sets `helpers` to the listed names; exits 1 when the list cannot be read or a line is no helper's name.
read_helpers() {
  local list=${BASH_SOURCE[0]%/*}/helpers
  [[ -r "$list" ]] || { echo "cannot read $list" >&2; exit 1; }
  if LC_ALL=C grep -vxE "$helper_pattern" "$list" >&2 || LC_ALL=C grep -E '.{65}' "$list" >&2; then
    echo "$list: not a helper's name (above)" >&2
    exit 1
  fi
  # shellcheck disable=SC2034 # read by the script that sources this file
  mapfile -t helpers <"$list"
}
