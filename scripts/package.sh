#!/usr/bin/env bash
# Builds the plugin for this machine and packs dist/soulbasics-<version>.soul with its checksum.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' plugin.toml)
crate=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
if [[ "$version" != "$crate" ]]; then
    echo "plugin.toml has version $version, Cargo.toml $crate" >&2
    exit 1
fi

target=$(rustc -vV | sed -n 's/^host: //p')
case "$target" in
    *windows*) library=soulbasics.dll ;;
    *darwin*) library=libsoulbasics.dylib ;;
    *) library=libsoulbasics.so ;;
esac

out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

# Paths of this machine do not belong into a package. A target folder of its own keeps the
# different flags from rebuilding everything in target/release.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$PWD=soulbasics --remap-path-prefix=$HOME=home --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo"
# With cargo-zigbuild a Linux package also runs on older distributions (glibc 2.28, as the
# server itself).
build=(cargo build)
built=target/package/release
if [[ "$target" == *-linux-gnu ]] && command -v cargo-zigbuild >/dev/null; then
    build=(cargo zigbuild --target "$target.2.28")
    built="target/package/$target/release"
fi
"${build[@]}" --locked --release --target-dir target/package
mkdir -p "$out/native/$target" "$out/docs" dist
cp "$built/$library" "$out/native/$target/"
cp plugin.toml README.md CHANGELOG.md "$out/"
cp -r lang "$out/"
cp docs/*.md "$out/docs/"
cp AGENTS.md "$out/"
cp -r docs/images "$out/docs/"
cp LICENSE NOTICE THIRD_PARTY_LICENSES "$out/"
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$out/RUST_STANDARD_LIBRARY.html"

file="soulbasics-$version.soul"
rm -f "dist/$file"
(cd "$out" && zip -X -q -r -9 "$OLDPWD/dist/$file" .)
(cd dist && sha256sum "$file" > SHA256SUMS)
unzip -l "dist/$file"
