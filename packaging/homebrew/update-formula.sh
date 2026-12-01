#!/bin/sh
# Writes the Homebrew formula for a release from its SHA256SUMS, into the tap if one is given.
#
#   packaging/homebrew/update-formula.sh v6.3.0                  writes packaging/homebrew/ani-cli-plus.rb
#   packaging/homebrew/update-formula.sh v6.3.0 ../homebrew-tap   also copies it to <tap>/Formula/
#
# The release has to exist (a pushed v* tag builds it, see .github/workflows/release.yml).

set -eu
tag="${1:?usage: update-formula.sh vX.Y.Z [tap dir]}"
tap="${2:-}"
repo="alt-plus-f4/ani-cli-plus"
here="$(cd "$(dirname "$0")" && pwd)"
sums="$(curl -fsSL "https://github.com/$repo/releases/download/$tag/SHA256SUMS")" || {
    echo "No SHA256SUMS for $tag: is the release built?" >&2
    exit 1
}
sha() { printf '%s\n' "$sums" | awk -v f="ani-cli-plus-$1.tar.gz" '$2 == f { print $1 }'; }
for t in aarch64-apple-darwin x86_64-apple-darwin aarch64-unknown-linux-musl x86_64-unknown-linux-musl; do
    [ -n "$(sha "$t")" ] || { echo "$tag has no build for $t" >&2; exit 1; }
done

sed -e "s/@VERSION@/${tag#v}/g" -e "s/@TAG@/$tag/g" \
    -e "s/@SHA_MAC_ARM@/$(sha aarch64-apple-darwin)/" \
    -e "s/@SHA_MAC_X86@/$(sha x86_64-apple-darwin)/" \
    -e "s/@SHA_LINUX_ARM@/$(sha aarch64-unknown-linux-musl)/" \
    -e "s/@SHA_LINUX_X86@/$(sha x86_64-unknown-linux-musl)/" \
    "$here/ani-cli-plus.rb.in" >"$here/ani-cli-plus.rb"
echo "Wrote $here/ani-cli-plus.rb ($tag)"
if [ -n "$tap" ]; then
    mkdir -p "$tap/Formula"
    cp "$here/ani-cli-plus.rb" "$tap/Formula/ani-cli-plus.rb"
    echo "Copied to $tap/Formula/ani-cli-plus.rb"
fi
