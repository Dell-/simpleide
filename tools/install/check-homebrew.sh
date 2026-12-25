#!/usr/bin/env bash
# Installs the packed "Simple IDE.app" with Homebrew from a tap made here, and starts it as the formula tells the user
# to; the workflow "Release" runs this on macOS, on a machine that is thrown away.
#   tools/install/check-homebrew.sh <zip> <version>
set -euo pipefail
usage="usage: check-homebrew.sh <zip> <version>"
zip=${1:?$usage}
version=${2:?$usage}
export HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_INSTALL_CLEANUP=1
zip=$(cd "$(dirname "$zip")" && pwd -P)/$(basename "$zip")
sum=$(shasum -a 256 "$zip" | cut -d' ' -f1)
brew tap-new --no-git check/local
formula=$(brew --repository check/local)/Formula/simple-ide.rb
mkdir -p "$(dirname "$formula")"
"$(dirname "$0")/homebrew-formula.sh" "$version" "$sum" "file://$zip" >"$formula"
brew style "$formula"
brew install check/local/simple-ide
brew test check/local/simple-ide
[[ "$(simple-ide --version)" == "simple-ide $version" ]]
keg=$(cd "$(brew --prefix simple-ide)" && pwd -P)
program="$keg/Simple IDE.app/Contents/MacOS/simple-ide"
fail() { echo "Homebrew: $1" >&2; pkill -f "$program" || true; exit 1; }
marks=$(xattr -r "$keg/Simple IDE.app")
[[ "$marks" != *com.apple.quarantine* ]] || fail "the app has the quarantine mark"
codesign --verify --strict "$keg/Simple IDE.app"
ln -sfn "$(brew --prefix simple-ide)/Simple IDE.app" /Applications/
open "/Applications/Simple IDE.app" || fail "macOS does not open it"
sleep 15
# By name: through the link the process may be listed under either path.
pgrep -fl "Simple IDE.app/Contents/MacOS/simple-ide" || fail "the opened app ended"
# It must leave its own files to Homebrew.
[[ ! -e "$keg/Simple IDE.app/Contents/MacOS/.simple-ide" ]] || fail "the app updates itself"
pkill -f "Simple IDE.app/Contents/MacOS/simple-ide"
sleep 3

# The next version, made of the same zip: the icon leads to it, and the old one is gone.
"$(dirname "$0")/homebrew-formula.sh" "$version" "$sum" "file://$zip" |
  sed 's/^  version ".*"/  version "999.0.0"/' >"$formula"
HOMEBREW_NO_INSTALL_CLEANUP='' brew upgrade check/local/simple-ide
[[ ! -e "$keg" ]] || fail "the old version is still there"
open "/Applications/Simple IDE.app" || fail "macOS does not open the upgraded app"
sleep 10
pgrep -fl "Simple IDE.app/Contents/MacOS/simple-ide" || fail "the upgraded app ended"
pkill -f "Simple IDE.app/Contents/MacOS/simple-ide"
echo "Homebrew: ok"
