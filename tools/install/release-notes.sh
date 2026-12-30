#!/usr/bin/env bash
# Writes the texts of a release; the workflow "Release" runs this.
#   tools/install/release-notes.sh <version> <previous version, or nothing> <folder>
# <folder>/notes: the bullets of CHANGELOG.md for every version after <previous>, one a line, for the update's manifest;
# without a previous release those of <version> alone. <folder>/notes.md: the same for the release's page, with the demos
# (docs/demos/README.md) whose "Since" line names one of these versions.
set -euo pipefail
version=${1:?usage: release-notes.sh <version> <previous> <folder>}
previous=${2-}
out=${3:?usage: release-notes.sh <version> <previous> <folder>}
root=$(cd "$(dirname "$(readlink -f "${BASH_SOURCE[0]}")")/../.." && pwd)
root=${NOTES_ROOT:-$root}
repository=${GITHUB_REPOSITORY:-Dell-/simpleide}
refuse() { echo "release-notes.sh: $1" >&2; exit 1; }
number='^[0-9]+\.[0-9]+\.[0-9]+$'
[[ $version =~ $number && ( -z $previous || $previous =~ $number ) ]] || refuse "a version is three numbers"
[[ $version != "$previous" && "$(printf '%s\n' "$previous" "$version" | sort -V | tail -n 1)" == "$version" ]] ||
  refuse "$version is not higher than the latest release $previous"
grep -qE "^## ${version//./\\.}( |\$)" "$root/CHANGELOG.md" || refuse "CHANGELOG.md has no section $version"
! grep -nE '^\*Since .*[Uu]nreleased' "$root/docs/demos/README.md" >&2 || refuse "a demo names no version"
sort_key='function key(v,  p) { split(v, p, "."); return p[1] * 1000000 + p[2] * 1000 + p[3] }'
awk -v from="$version" -v to="$previous" "$sort_key"'
  /^## [0-9]/ { inside = $2 == from || (to != "" && key($2) < key(from) && key($2) > key(to)); if (inside) print $2 }' \
  "$root/CHANGELOG.md" >"$out/versions"
awk 'FNR == NR { taken[$1]; next } /^## / { inside = $2 in taken; next } inside && sub(/^- /, "")' \
  "$out/versions" "$root/CHANGELOG.md" >"$out/notes"
[[ -s "$out/notes" ]] || refuse "CHANGELOG.md has no notes for $version"
{
  sed 's/^/- /' "$out/notes"
  awk 'FNR == NR { released[$1]; next }
    /^### / { title = substr($0, 5); show = 0 }
    /^\*Since / { gsub(/[^0-9.]+/, " "); n = split($0, named, " "); for (i = 1; i <= n; i++) if (named[i] in released) show = 1 }
    show && match($0, /\([a-z0-9-]+\.gif\)$/) { print substr($0, RSTART + 1, RLENGTH - 2) "\t" title; show = 0 }' \
    "$out/versions" "$root/docs/demos/README.md" >"$out/demos"
  [[ ! -s "$out/demos" ]] || printf '\n## How it works\n'
  while IFS=$'\t' read -r file title; do
    [[ -f "$root/docs/demos/$file" ]] || refuse "docs/demos/$file is missing"
    printf '\n**%s**\n\n![%s](https://github.com/%s/raw/v%s/docs/demos/%s)\n' "$title" "$title" "$repository" "$version" "$file"
  done <"$out/demos"
  cat <<MD

## Run
- **Linux x86_64:** \`tar xzf simple-ide-$version-linux-x86_64.tar.gz\`, then \`./simple-ide <folder>\`. Needs glibc 2.39 or
  newer, Vulkan, X11 or Wayland, fontconfig, libxkbcommon.
- **macOS, Apple silicon:** \`brew install dell-/tap/simple-ide\`, then the command it prints, which adds the app to
  Applications. Or without Homebrew: open \`simple-ide-$version-macos-aarch64.app.zip\` and move \`Simple IDE.app\` to Applications before
  its first start. macOS refuses it once: run \`xattr -dr com.apple.quarantine "/Applications/Simple IDE.app"\`, or press
  "Open Anyway" in System Settings, "Privacy & Security". The \`tar.gz\` holds the bare programs, for updates and for
  the command line: keep \`simple-ide\` and \`simple-ide-terminal-host\` together in one folder, and after a download with
  a browser run \`xattr -d com.apple.quarantine simple-ide simple-ide-terminal-host\` there. Started from Finder, that
  \`simple-ide\` opens Terminal too.
- **Windows x86_64:** unpack with \`tar -xzf\` in PowerShell and start \`simple-ide.exe <folder>\`; at the warning choose
  "More info", then "Run anyway". Terminals need Windows 10 1809 or later and end with the window, also at a restart or
  an update. Deleting to the trash does not work there yet.
  It has no console: when it cannot start, and for \`--version\` typed in a console, it shows nothing.
  Unpack into a folder of its own and keep \`simple-ide.exe\` and \`simple-ide-terminal-host.exe\` together in it.

The builds for macOS and Windows are not signed. Nobody has used the window of the macOS build yet. The window and the
terminals on Windows were checked on one PC with an NVIDIA card; copying with the mouse, switching the keyboard language
and network folders were not tried there.
The program from an archive updates itself in its folder, so give it a folder of its own; for \`Simple IDE.app\` this is not
tried yet.
MD
} >"$out/notes.md"
rm "$out/versions" "$out/demos"
