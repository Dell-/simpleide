#!/usr/bin/env bash
# The sandboxed launcher: the only way a check starts the real app. Bubblewrap: all of / read-only, an empty
# /tmp (plus the X socket of the display), empty mounts over the real HOME, /run and known socket folders elsewhere,
# no network, and one writable folder, the scratch. The environment is built from nothing. Ends with the program's exit code.
# Usage: run.sh --scratch <dir> [--display :<n>] [--env NAME=VALUE]... [--ro <path>]... -- <program> [args...]
# Exit 2: refused, nothing started. Exit 69: bubblewrap missing or cannot make the sandbox, nothing ran, no fallback.
# Env: BWRAP (bubblewrap), X11_DIR (folder of the X sockets).
set -uo pipefail
# shellcheck source=../install/read-helpers.sh
source "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/../install/read-helpers.sh"

BWRAP=${BWRAP:-bwrap}
X11_DIR=${X11_DIR:-/tmp/.X11-unix}
# Variables the launcher sets itself; a caller may not set them with --env.
OWN_VARIABLES=" HOME XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME XDG_CACHE_HOME XDG_RUNTIME_DIR CLAUDE_CONFIG_DIR DISPLAY WAYLAND_DISPLAY DISABLE_AUTOUPDATER "

refuse() {
  echo "run.sh: $*" >&2
  exit 2
}

scratch= display= env_pairs=() ro_paths=()
while (($#)); do
  case $1 in
    --scratch) scratch=${2:?usage: --scratch <dir>}; shift 2 ;;
    --display) display=${2:?usage: --display :<n>}; shift 2 ;;
    --env) env_pairs+=("${2:?usage: --env NAME=VALUE}"); shift 2 ;;
    --ro) ro_paths+=("${2:?usage: --ro <path>}"); shift 2 ;;
    --) shift; break ;;
    *) refuse "usage: run.sh --scratch <dir> [--display :<n>] [--env NAME=VALUE]... [--ro <path>]... -- <program> [args...]" ;;
  esac
done
(($#)) || refuse "no program after --"
[[ -n $scratch ]] || refuse "--scratch is required"

# The real HOME is the user database's, never the caller's $HOME.
uid=$(id -u)
real_home=$(realpath -m "$(getent passwd "$uid" | cut -d: -f6)")

[[ -d $scratch ]] || refuse "the scratch $scratch is not a folder"
# Symlinks are resolved for the checks only; the program sees the path it was given.
scratch_real=$(realpath -e "$scratch")
[[ $scratch_real != / ]] || refuse "the scratch is /"
[[ $scratch_real != "$real_home" && $real_home != "$scratch_real"/* ]] || refuse "the scratch is the real HOME or a folder above it"
[[ $scratch_real != "$real_home"/.* ]] || refuse "the scratch is inside a dot folder of the real HOME"
[[ $scratch == /* ]] || scratch=$PWD/$scratch

if [[ -n $display ]]; then
  [[ $display =~ ^:16[0-9]$ ]] || refuse "the display $display is outside :160-:169"
  [[ -e $X11_DIR/X${display#:} ]] || refuse "the display $display has no socket in $X11_DIR"
fi

for pair in "${env_pairs[@]}"; do
  name=${pair%%=*}
  [[ $pair == *=* && $name =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]] || refuse "--env wants NAME=VALUE, got $pair"
  [[ $OWN_VARIABLES != *" $name "* ]] || refuse "--env $name is set by the launcher"
done

for path in "${ro_paths[@]}"; do
  resolved=$(realpath -m "$path")
  [[ $resolved != "$real_home" && $real_home != "$resolved"/* ]] || refuse "--ro $path is the real HOME or a folder above it"
done

command -v "$BWRAP" >/dev/null 2>&1 || { echo "run.sh: bubblewrap ($BWRAP) is missing; nothing was started" >&2; exit 69; }

program=$1
shift
[[ $program == */* ]] || program=$(command -v "$program") || refuse "no program $program in PATH"
[[ $program == /* ]] || program=$PWD/$program

home=$scratch/home
mkdir -p "$home/.config" "$home/.local/share" "$home/.local/state" "$home/.cache" "$home/run"
chmod 700 "$home/run"
# The terminal host's socket lies in $XDG_RUNTIME_DIR/simple-ide; its path holds 107 bytes, which leaves the folder 78.
runtime=$home/run
if (($(printf %s "$runtime/simple-ide" | wc -c) > 78)); then
  runtime=/run/user/$uid
  echo "run.sh: $home/run/simple-ide is over 78 bytes, too long for a terminal's socket:" \
    "XDG_RUNTIME_DIR is $runtime, inside the sandbox" >&2
fi

args=(--unshare-pid --unshare-net --die-with-parent --new-session
  --ro-bind / / --dev /dev --proc /proc --tmpfs /tmp --tmpfs "$real_home")
# A fresh /run: a path socket of the system (docker, snapd, the system bus) stays connectable through a read-only bind.
args+=(--tmpfs /run --dir "/run/user/$uid")
[[ -z $display ]] || args+=(--bind "$X11_DIR/X${display#:}" "/tmp/.X11-unix/X${display#:}")
# What lies under the real HOME is hidden by the empty folder: the program, its helpers and the --ro paths come back
# read-only.
if [[ $program == "$real_home"/* || $(realpath -m "$program") == "$real_home"/* ]]; then
  args+=(--ro-bind "$program" "$program")
  read_helpers
  folder=$(dirname -- "$(realpath -m "$program")")
  # A program given by its link is mounted at the link's path, and looks for its helpers there.
  link=$(dirname -- "$program")
  for name in "${helpers[@]}"; do
    [[ -f $folder/$name ]] || continue
    args+=(--ro-bind "$folder/$name" "$folder/$name")
    [[ $link == "$folder" || $link != "$real_home"/* ]] || args+=(--ro-bind "$folder/$name" "$link/$name")
  done
fi
for path in "${ro_paths[@]}"; do
  args+=(--ro-bind "$path" "$path")
done
args+=(--bind "$scratch" "$scratch")
# Some programs (Anbox, for one) keep a socket outside /run: masked after the caller's mounts as well.
anbox_sockets=/var/snap/anbox/common/sockets
[[ ! -d $anbox_sockets ]] || args+=(--tmpfs "$anbox_sockets")
args+=(--clearenv
  --setenv PATH /usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin --setenv LANG C.UTF-8
  --setenv HOME "$home" --setenv XDG_CONFIG_HOME "$home/.config" --setenv XDG_DATA_HOME "$home/.local/share"
  --setenv XDG_STATE_HOME "$home/.local/state" --setenv XDG_CACHE_HOME "$home/.cache"
  --setenv XDG_RUNTIME_DIR "$runtime" --setenv DISABLE_AUTOUPDATER 1)
[[ -z $display ]] || args+=(--setenv DISPLAY "$display")
for pair in "${env_pairs[@]}"; do
  args+=(--setenv "${pair%%=*}" "${pair#*=}")
done

# Unlink the readiness file before launching. The descriptor keeps its contents available until exit.
info=$(mktemp "$scratch/.sandbox-info.XXXXXX") || exit 69
if ! exec 3<>"$info"; then
  rm -f -- "$info"
  exit 69
fi
rm -- "$info" || exit 69
"$BWRAP" --info-fd 3 "${args[@]}" -- "$program" "$@"
status=$?
if ((status != 0)) && [[ ! -s /proc/self/fd/3 ]]; then
  echo "run.sh: bubblewrap could not make the sandbox (exit $status); nothing ran" >&2
  exit 69
fi
exit "$status"
