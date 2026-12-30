# shellcheck shell=bash
# Sourced by the scripts that build the program: the chosen set of components. <root>/components.local lists
# one component feature of crates/app/Cargo.toml a line, `#` starts a comment; without the file everything is built.

components_stop() {
  echo "components.local: $*" >&2
  exit 1
}

# read_components <root>: sets `component_args` to what `cargo build` gets for the list, nothing without the file, and
# says which components are left out. `builds_component` then answers for the set.
read_components() {
  component_args=()
  left_out=()
  local list=$1/components.local manifest=$1/crates/app/Cargo.toml
  [[ -e $list || -L $list ]] || return 0
  [[ -f $list && -r $list ]] || components_stop "cannot read $list"

  # The known ids are what `default` names; a feature's own line names the parts it needs.
  local -A needs=() listed=()
  local line section='' known=''
  while IFS= read -r line; do
    if [[ $line == '['* ]]; then
      section=$line
    elif [[ $section == '[features]' && $line =~ ^([a-z0-9-]+)\ =\ \[(.*)\]$ ]]; then
      local name=${BASH_REMATCH[1]} items=${BASH_REMATCH[2]//[\", ]/ }
      if [[ $name == default ]]; then known=$items; else needs[$name]=$items; fi
    fi
  done <"$manifest"
  local -a ids
  read -ra ids <<<"$known"
  ((${#ids[@]})) || components_stop "no default features found in $manifest"
  local id
  for id in "${ids[@]}"; do
    [[ -n ${needs[$id]+read} ]] || components_stop "cannot read the feature '$id' in $manifest"
  done

  local chosen=()
  while IFS= read -r line || [[ -n $line ]]; do
    line=${line%%#*}
    # Trimming a long run of blanks takes Bash minutes.
    ((${#line} <= 200)) || components_stop "a line is longer than 200 characters"
    line=${line#"${line%%[![:space:]]*}"}
    line=${line%"${line##*[![:space:]]}"}
    [[ -n $line ]] || continue
    [[ $line =~ ^[a-z0-9-]+$ && " ${ids[*]} " == *" $line "* ]] ||
      components_stop "unknown component $(printf %q "$line"); the known ones are: ${ids[*]}"
    [[ -n ${listed[$line]:-} ]] || chosen+=("$line")
    listed[$line]=1
  done <"$list"

  # Cargo would add a needed part in silence.
  local need
  for id in ${chosen[@]+"${chosen[@]}"}; do
    for need in ${needs[$id]:-}; do
      [[ " ${ids[*]} " != *" $need "* || -n ${listed[$need]:-} ]] ||
        components_stop "$id needs $need, which is not listed"
    done
  done

  for id in "${ids[@]}"; do
    [[ -n ${listed[$id]:-} ]] || left_out+=("$id")
  done
  ((${#left_out[@]} == 0)) || echo "components.local: left out: ${left_out[*]}"
  local IFS=,
  # shellcheck disable=SC2034 # the sourcing script reads it
  component_args=(--no-default-features --features "${chosen[*]:-}")
}

builds_component() {
  [[ " ${left_out[*]:-} " != *" $1 "* ]]
}
