#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(awk -F'"' '/^version = / {print $2; exit}' Cargo.toml)
name="Oreillette-$version-macos-arm64"
stage=$(mktemp -d "$PWD/target-package.XXXXXX")
trap 'rm -r "$stage"' EXIT
export MACOSX_DEPLOYMENT_TARGET=15.0
export RUSTFLAGS="--remap-path-prefix=$HOME=/build"
cargo build --release --locked
app="$stage/$name/Oreillette.app"
mkdir -p "$app/Contents/MacOS"
cp native/Info.plist "$app/Contents/"
cp target/release/oreillette "$app/Contents/MacOS/"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
cp README.md "$stage/$name/"
cp -R docs "$stage/$name/"
licenses="$stage/$name/ThirdParty"
fluid=native/.build/checkouts/FluidAudio
mkdir -p "$licenses"
cp "$fluid/LICENSE" "$licenses/FluidAudio.txt"
cp -R "$fluid/ThirdPartyLicenses" "$licenses/FluidAudio"
cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" "$licenses/Rust.html"
cargo metadata --locked --offline --format-version 1 | node scripts/notices.mjs "$licenses"
ditto -c -k --norsrc --keepParent "$stage/$name" "target/$name.zip"
cd target
shasum -a 256 "$name.zip" > SHA256SUMS
