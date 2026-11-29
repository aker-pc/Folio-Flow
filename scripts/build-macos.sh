#!/usr/bin/env bash
# Builds and verifies a macOS app bundle for the current architecture.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-$ROOT/dist/Folio Flow.app}"
CONTENTS="$OUT/Contents"
MACOS="$CONTENTS/MacOS"
RESOURCES="$CONTENTS/Resources"
CHECKS="$ROOT/target/checks"

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "error: this script must run on macOS" >&2
    exit 1
fi

case "$(uname -m)" in
    arm64) TARGET=aarch64-apple-darwin ;;
    x86_64) TARGET=x86_64-apple-darwin ;;
    *)
        echo "error: unsupported macOS architecture: $(uname -m)" >&2
        exit 1
        ;;
esac

cd "$ROOT"
cargo build --release --locked

mkdir -p "$MACOS" "$RESOURCES" "$CHECKS"
cp "$ROOT/target/release/folio" "$MACOS/Folio Flow"
cp "$ROOT/target/release/libpdfium.dylib" "$MACOS/"
cp "$ROOT/LICENSE" "$RESOURCES/LICENSE.txt"
cp "$ROOT/assets/icons/LICENSE" "$RESOURCES/LICENSE.lucide"
cp "$ROOT/vendor/pdfium/$TARGET/LICENSE.pdfium" "$RESOURCES/"
cp "$ROOT/docs/USAGE.zh-CN.md" "$RESOURCES/"

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -n 1)"
cat > "$CONTENTS/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>zh_CN</string>
    <key>CFBundleDisplayName</key>
    <string>Folio Flow</string>
    <key>CFBundleExecutable</key>
    <string>Folio Flow</string>
    <key>CFBundleIdentifier</key>
    <string>com.kelsoz.folioflow</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Folio Flow</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$VERSION</string>
    <key>CFBundleVersion</key>
    <string>$VERSION</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeExtensions</key>
            <array>
                <string>pdf</string>
            </array>
            <key>CFBundleTypeName</key>
            <string>PDF Document</string>
            <key>CFBundleTypeRole</key>
            <string>Editor</string>
            <key>LSHandlerRank</key>
            <string>Alternate</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>com.adobe.pdf</string>
            </array>
        </dict>
    </array>
</dict>
</plist>
EOF

BINARY="$MACOS/Folio Flow"
SMOKE="$CHECKS/portable-export.md"
rm -f "$SMOKE"
"$BINARY" --export-markdown "$ROOT/tests/fixtures/sample.pdf" "$SMOKE"
MARKDOWN="$(<"$SMOKE")"
if [[ "$MARKDOWN" != *Introduction* || "$MARKDOWN" != *Results* ]]; then
    echo "error: portable export did not contain the expected fixture content" >&2
    exit 1
fi

binary_hash="$(shasum -a 256 "$BINARY" | cut -d ' ' -f 1)"
pdfium_hash="$(shasum -a 256 "$MACOS/libpdfium.dylib" | cut -d ' ' -f 1)"
binary_bytes="$(stat -f '%z' "$BINARY")"
pdfium_bytes="$(stat -f '%z' "$MACOS/libpdfium.dylib")"
built_at="$(date -u +'%Y-%m-%dT%H:%M:%SZ')"
cat > "$RESOURCES/build-info.json" <<EOF
{
  "product": "Folio Flow",
  "built_at_utc": "$built_at",
  "platform": "macOS $TARGET",
  "portable_export_check": "passed",
  "files": {
    "Folio Flow": { "bytes": $binary_bytes, "sha256": "$binary_hash" },
    "libpdfium.dylib": { "bytes": $pdfium_bytes, "sha256": "$pdfium_hash" }
  }
}
EOF

codesign --force --deep --sign - "$OUT"
echo "Ready: $OUT"
