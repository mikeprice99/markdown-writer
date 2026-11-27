#!/bin/sh
# Builds the Mac app and disk image: target/mac/MarkdownWriter-<version>-mac.dmg
#
#   sh installer/build-mac.sh
#
# The app is universal (Apple silicon and Intel). It needs both Rust targets:
#   rustup target add aarch64-apple-darwin x86_64-apple-darwin
#
# The app is signed ad hoc, not with an Apple Developer ID, so the first time
# it is opened macOS asks the person to allow it in System Settings.

set -eu
cd "$(dirname "$0")/.."

# The version comes from Cargo.toml, so there is one place to change it.
version=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' Cargo.toml | head -n 1)
echo "Markdown Writer $version"

cargo build --release --target aarch64-apple-darwin
cargo build --release --target x86_64-apple-darwin

out=target/mac
app="$out/Markdown Writer.app"
rm -rf "$out"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

lipo -create -output "$app/Contents/MacOS/markdown-writer" \
    target/aarch64-apple-darwin/release/markdown-writer \
    target/x86_64-apple-darwin/release/markdown-writer

# The icon, at the sizes macOS asks for, from assets/icon.png.
iconset="$out/AppIcon.iconset"
mkdir -p "$iconset"
for s in 16 32 128 256 512; do
    sips -z $s $s assets/icon.png --out "$iconset/icon_${s}x${s}.png" >/dev/null
    d=$((s * 2))
    if [ $d -le 512 ]; then
        sips -z $d $d assets/icon.png --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
    fi
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"
rm -rf "$iconset"

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>Markdown Writer</string>
    <key>CFBundleDisplayName</key>
    <string>Markdown Writer</string>
    <key>CFBundleIdentifier</key>
    <string>io.github.mikeprice99.markdown-writer</string>
    <key>CFBundleExecutable</key>
    <string>markdown-writer</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$version</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.productivity</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSHumanReadableCopyright</key>
    <string>Copyright (c) 2026 Mike Price. MIT License.</string>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key>
            <string>Markdown document</string>
            <key>CFBundleTypeRole</key>
            <string>Editor</string>
            <key>LSHandlerRank</key>
            <string>Default</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>net.daringfireball.markdown</string>
            </array>
        </dict>
    </array>
    <key>UTImportedTypeDeclarations</key>
    <array>
        <dict>
            <key>UTTypeIdentifier</key>
            <string>net.daringfireball.markdown</string>
            <key>UTTypeDescription</key>
            <string>Markdown document</string>
            <key>UTTypeConformsTo</key>
            <array>
                <string>public.plain-text</string>
            </array>
            <key>UTTypeTagSpecification</key>
            <dict>
                <key>public.filename-extension</key>
                <array>
                    <string>md</string>
                    <string>markdown</string>
                    <string>mdown</string>
                </array>
            </dict>
        </dict>
    </array>
</dict>
</plist>
EOF

codesign --force --deep --sign - "$app"

# A disk image with the app and a shortcut to Applications to drag it to.
stage="$out/dmg"
mkdir -p "$stage"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
dmg="$out/MarkdownWriter-$version-mac.dmg"
hdiutil create -volname "Markdown Writer $version" -srcfolder "$stage" -fs HFS+ -format UDZO -ov "$dmg" >/dev/null
rm -rf "$stage"

echo "Disk image: $dmg"
