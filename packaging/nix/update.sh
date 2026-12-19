#!/usr/bin/env bash
# Points the Nix package (package.nix) at a release: writes release.json, beside this script, from
# the release's SHA256SUMS.txt. Run it once the release is published, then commit release.json.
# Needs curl and sed, no Nix.
#
# Usage: packaging/nix/update.sh <tag>      (v0.0.9-beta)
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TAG="${1:?usage: update.sh <tag of a release, such as v0.0.9-beta>}"
VERSION="${TAG#v}"
SUMS="$(curl -fsSL "https://github.com/bearcraft-studios/procraft/releases/download/$TAG/SHA256SUMS.txt")"

# the SHA-256 of that release's archive for <arch>
sum() {
  local file="procraft-$VERSION-linux-$1.tar.gz" found
  found="$(sed -nE "s/^([0-9a-f]{64}) [ *]${file//./\\.}\r?\$/\1/p" <<<"$SUMS")"
  if [ -z "$found" ]; then
    echo "error: $TAG's SHA256SUMS.txt has no $file" >&2
    return 1
  fi
  printf '%s' "$found"
}
X86_64="$(sum x86_64)"
AARCH64="$(sum aarch64)"

cat >"$HERE/release.json" <<JSON
{
  "version": "$VERSION",
  "sha256": {
    "x86_64": "$X86_64",
    "aarch64": "$AARCH64"
  }
}
JSON
echo "release.json is at $TAG"
