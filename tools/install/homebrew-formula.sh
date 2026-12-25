#!/usr/bin/env bash
# Prints the Homebrew formula of a release; it lies in the repository Dell-/homebrew-tap.
#   tools/install/homebrew-formula.sh <version> <sha256 of the macOS app's zip> [<address of the zip>]
set -euo pipefail
usage="usage: homebrew-formula.sh <version> <sha256> [<address>]"
version=${1:?$usage}
sum=${2:?$usage}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "not a version: $version" >&2; exit 1; }
[[ $sum =~ ^[0-9a-f]{64}$ ]] || { echo "not a SHA-256: $sum" >&2; exit 1; }
address=${3:-https://github.com/Dell-/simpleide/releases/download/v$version/simple-ide-$version-macos-aarch64.app.zip}
cat <<RUBY
class SimpleIde < Formula
  desc "Small, fast desktop IDE: a file tree, terminals and a text editor"
  homepage "https://github.com/Dell-/simpleide"
  url "$address"
  version "$version"
  sha256 "$sum"
  license "Apache-2.0"

  depends_on arch: :arm64
  depends_on :macos

  def install
    # Homebrew may already stand in the archive's only folder, the app itself.
    app = File.directory?("Simple IDE.app") ? "Simple IDE.app/Contents" : "Contents"
    (prefix/"Simple IDE.app").install app
    bin.install_symlink prefix/"Simple IDE.app/Contents/MacOS/simple-ide"
  end

  def caveats
    <<~EOS
      If Applications holds an older Simple IDE.app, move it to the Trash first.
      To start Simple IDE from its icon, add it to Applications once:
        ln -sfn "#{opt_prefix}/Simple IDE.app" /Applications/
      Before you uninstall simple-ide, remove the icon:
        rm "/Applications/Simple IDE.app"
    EOS
  end

  test do
    assert_equal "simple-ide #{version}", shell_output("#{bin}/simple-ide --version").strip
  end
end
RUBY
