#!/bin/sh
# Builds dist/appstore/*.pkg, signed for the Mac App Store.
#
# Apple's automatic signing supplies the certificates and the provisioning
# profile, so none are stored here. Needs APPLE_TEAM_ID, and either an account
# signed in to Xcode or ASC_KEY_PATH, ASC_KEY_ID and ASC_ISSUER_ID.
#
#   BUILD_NUMBER  must be higher for every upload (default 1)
#   UPLOAD=1      sends the build to App Store Connect instead of saving it
set -eu
cd "$(dirname "$0")/.."
: "${APPLE_TEAM_ID:?set APPLE_TEAM_ID}"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
build=${BUILD_NUMBER:-1}
id=io.github.jeremib.peekmd
archive=target/peekmd.xcarchive
app=$archive/Products/Applications/peekmd.app
export MACOSX_DEPLOYMENT_TARGET=11.0

rustup target add aarch64-apple-darwin x86_64-apple-darwin
SANDBOX=1 ./scripts/bundle-macos.sh
for arch in aarch64 x86_64; do
  cargo build --release --locked --target "$arch-apple-darwin"
done

rm -rf "$archive" dist/appstore
mkdir -p "$archive/Products/Applications" dist/appstore
cp -R target/peekmd.app "$app"
lipo -create -output "$app/Contents/MacOS/peekmd" \
  target/aarch64-apple-darwin/release/peekmd target/x86_64-apple-darwin/release/peekmd
plutil -replace CFBundleVersion -string "$build" "$app/Contents/Info.plist"
# The export step replaces this signature but keeps its entitlements.
codesign --force --sign - --entitlements scripts/sandbox.entitlements "$app"

cat > "$archive/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>ArchiveVersion</key><integer>2</integer>
  <key>CreationDate</key><date>$(date -u +%Y-%m-%dT%H:%M:%SZ)</date>
  <key>Name</key><string>peekmd</string>
  <key>SchemeName</key><string>peekmd</string>
  <key>ApplicationProperties</key>
  <dict>
    <key>ApplicationPath</key><string>Applications/peekmd.app</string>
    <key>Architectures</key><array><string>arm64</string><string>x86_64</string></array>
    <key>CFBundleIdentifier</key><string>$id</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$build</string>
    <key>SigningIdentity</key><string>-</string>
    <key>Team</key><string>$APPLE_TEAM_ID</string>
  </dict>
</dict>
</plist>
PLIST

destination=export
if [ "${UPLOAD:-}" = 1 ]; then destination=upload; fi
cat > target/ExportOptions.plist <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>method</key><string>app-store-connect</string>
  <key>destination</key><string>$destination</string>
  <key>signingStyle</key><string>automatic</string>
  <key>teamID</key><string>$APPLE_TEAM_ID</string>
  <key>manageAppVersionAndBuildNumber</key><false/>
</dict>
</plist>
PLIST

set --
if [ -n "${ASC_KEY_PATH:-}" ]; then
  set -- -authenticationKeyPath "$ASC_KEY_PATH" -authenticationKeyID "$ASC_KEY_ID" \
    -authenticationKeyIssuerID "$ASC_ISSUER_ID"
fi
xcodebuild -exportArchive -archivePath "$archive" -exportPath dist/appstore \
  -exportOptionsPlist target/ExportOptions.plist -allowProvisioningUpdates "$@"
