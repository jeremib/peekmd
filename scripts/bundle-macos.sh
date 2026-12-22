#!/bin/sh
# Builds target/peekmd.app, which registers as a viewer for Markdown files.
set -eu
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=target/peekmd.app

cargo build --release --locked
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp assets/peekmd.icns "$app/Contents/Resources/peekmd.icns"
cp target/release/peekmd "$app/Contents/MacOS/peekmd"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>io.github.jeremib.peekmd</string>
  <key>CFBundleName</key><string>peekmd</string>
  <key>CFBundleExecutable</key><string>peekmd</string>
  <key>CFBundleIconFile</key><string>peekmd</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>CFBundleSupportedPlatforms</key><array><string>MacOSX</string></array>
  <!-- Only the encryption built into macOS is used, for HTTPS. -->
  <key>ITSAppUsesNonExemptEncryption</key><false/>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Markdown document</string>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>Alternate</string>
      <key>LSItemContentTypes</key>
      <array><string>net.daringfireball.markdown</string></array>
    </dict>
  </array>
  <key>UTImportedTypeDeclarations</key>
  <array>
    <dict>
      <key>UTTypeIdentifier</key><string>net.daringfireball.markdown</string>
      <key>UTTypeDescription</key><string>Markdown document</string>
      <key>UTTypeConformsTo</key><array><string>public.plain-text</string></array>
      <key>UTTypeTagSpecification</key>
      <dict>
        <key>public.filename-extension</key>
        <array>
          <string>md</string><string>markdown</string><string>mdown</string>
          <string>mkd</string><string>mkdn</string><string>mdx</string>
        </array>
      </dict>
    </dict>
  </array>
</dict>
</plist>
PLIST
# Ad-hoc signature: enough to run locally, not notarised for distribution.
# SANDBOX=1 applies the App Sandbox, as the Mac App Store requires.
if [ "${SANDBOX:-}" = 1 ]; then
  codesign --force --sign - --entitlements scripts/sandbox.entitlements "$app"
else
  codesign --force --sign - "$app"
fi
echo "Built $app"
