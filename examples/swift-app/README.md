# Embed the native tool in a Swift app

Swift tools are available starting with [v0.4.0](https://github.com/etoilee-ai/agent-cli-maintenance/releases/tag/v0.4.0).
The build needs Xcode with Swift 6, Python 3.9+ and the downloaded assets. The app uses
the helper in its own bundle and needs neither Python, Node nor Rust to run maintenance.
An npm-installed provider can still need Node.

## Lock and build

Pin the Swift package to the exact release and commit its resolved revision in
`Package.resolved`. Keep the matching release's **manifest SHA-256** in your reviewed
build configuration alongside the version and revision. Obtain the digest from a
trusted release or a verified CI artifact when updating the pin. Downloading a fresh
checksum alongside the assets on every build does not pin their contents.

Run this example from that SDK checkout. Set `VERSION` to the version without the v,
`REVISION` to the full commit, `MANIFEST_SHA256` to the reviewed digest and `ARCH` to
the target architecture. The download example uses GitHub CLI on the build machine.

```bash
case "$ARCH" in
  arm64) target=darwin-arm64 ;;
  x86_64) target=darwin-x64 ;;
  *) exit 1 ;;
esac
assets=$(mktemp -d)
gh release download "v$VERSION" --repo etoilee-ai/agent-cli-maintenance \
  --pattern manifest.json --pattern "agent-cli-maintenance-$target.tar.gz" --dir "$assets"
bash examples/swift-app/build.sh "$assets" "$VERSION" "$REVISION" "$MANIFEST_SHA256" \
  "$ARCH" "$assets/Embedded Demo.app"
```

The example builds a UI-free Swift host. It checks the thin Mach-O CPU, archive and
executable hashes, sets mode 0755, signs the helper before the outer app and verifies
the sealed app. On a matching machine it also checks the native version and protocol
and runs the signed host against the helper. Cross-builds rely on the matching native
CI job for execution. A universal app can run the embed command once per architecture
to separate staging paths and use `lipo -create` before signing.

## Use your own app target

In a build phase before signing, pass the version and revision resolved by SwiftPM.
Use the script from the same pinned checkout. No release download happens in SwiftPM.

```bash
python3 scripts/swift_tools.py embed "$assets" \
  --version "$VERSION" --revision "$REVISION" --manifest-sha256 "$MANIFEST_SHA256" \
  --arch "$ARCH" --output "$TARGET_BUILD_DIR/$CONTENTS_FOLDER_PATH/Helpers/agent-cli-maintenance"
```

See [main.swift](Sources/EmbeddedDemo/main.swift) for the bundle-relative URL.
The example uses ad hoc signatures for local validation. Apply your distribution identity,
entitlements, hardened runtime and notarization as appropriate. Sign nested tools first
and the outer app last. Compare checksums before signing because signing changes the bytes.
