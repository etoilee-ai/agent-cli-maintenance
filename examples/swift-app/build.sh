#!/bin/bash
# From the SDK checkout, supply a fresh output path and a trusted release pin.
set -euo pipefail
if [[ $# != 6 ]]; then
    echo "usage: $0 ASSETS VERSION SDK_REVISION MANIFEST_SHA256 ARCH OUTPUT.app" >&2
    exit 2
fi
assets=$1 version=$2 revision=$3 digest=$4 arch=$5 app=$6
[[ "$app" == *.app && ! -e "$app" ]] || { echo "Expected a new .app path" >&2; exit 1; }
case "$arch" in arm64|x86_64) ;; *) echo "Unsupported Mac architecture" >&2; exit 1 ;; esac
if [[ -d .git || -f .git ]]; then
    [[ $(git rev-parse HEAD) == "$revision" ]] || { echo "SDK revision mismatch" >&2; exit 1; }
fi
build=(swift build --package-path examples/swift-app --arch "$arch" -c release)
"${build[@]}" -Xswiftc -warnings-as-errors
bin=$("${build[@]}" --show-bin-path)
mkdir -p "$app/Contents/MacOS"
install -m 755 "$bin/EmbeddedDemo" "$app/Contents/MacOS/EmbeddedDemo"
helper="$app/Contents/Helpers/agent-cli-maintenance"
python3 scripts/swift_tools.py embed "$assets" --version "$version" --revision "$revision" \
    --manifest-sha256 "$digest" --arch "$arch" --output "$helper"
for binary in "$helper" "$app/Contents/MacOS/EmbeddedDemo"; do
    lipo -verify_arch "$arch" "$binary"
done
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>EmbeddedDemo</string>
<key>CFBundleIdentifier</key><string>org.example.EmbeddedDemo</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>$version</string>
</dict></plist>
PLIST
# Local smoke test only. Distribution signing, entitlements and notarization belong to the host.
codesign --force --sign - "$helper"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
if [[ "$arch" == "$(uname -m)" ]]; then
    "$app/Contents/MacOS/EmbeddedDemo"
fi
