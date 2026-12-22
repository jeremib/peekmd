#!/bin/sh
# Builds a universal (Apple silicon and Intel) peekmd.app and dist/*.dmg.
set -eu
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=target/peekmd.app
export MACOSX_DEPLOYMENT_TARGET=11.0

rustup target add aarch64-apple-darwin x86_64-apple-darwin
./scripts/bundle-macos.sh
for arch in aarch64 x86_64; do
  cargo build --release --locked --target "$arch-apple-darwin"
done
lipo -create -output "$app/Contents/MacOS/peekmd" \
  target/aarch64-apple-darwin/release/peekmd target/x86_64-apple-darwin/release/peekmd
codesign --force --sign - "$app"
codesign --verify --strict "$app"
archs=$(lipo -archs "$app/Contents/MacOS/peekmd")
for arch in arm64 x86_64; do
  case " $archs " in
    *" $arch "*) ;;
    *) echo "missing $arch in: $archs" >&2; exit 1 ;;
  esac
done

rm -rf dist target/dmg
mkdir -p dist target/dmg
cp -R "$app" LICENSE-MIT LICENSE-APACHE target/dmg/
ln -s /Applications target/dmg/Applications
dmg="dist/peekmd-$version-macos-universal.dmg"
hdiutil create -volname peekmd -srcfolder target/dmg -ov -format UDZO "$dmg"
(cd dist && shasum -a 256 ./*.dmg > SHA256SUMS)
