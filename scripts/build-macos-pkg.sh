#!/usr/bin/env bash
# Build from the two macOS release artifact sets.
set -euo pipefail
artifacts=${1:?Usage: build-macos-pkg.sh ARTIFACT_DIR OUTPUT.pkg}
output=${2:?Missing output package path}
source_dir=$(cd "$(dirname "$0")/macos-pkg" && pwd)
version=$(cat "$source_dir/../../VERSION")
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

support="$stage/root/Library/Pontia"
mkdir -p "$stage"/{scripts,arm64,x86_64,universal} "$stage/root/private/etc/paths.d" "$support/bin"
sign_code() {
    if [[ -n ${MACOS_APPLICATION_IDENTITY:-} ]]; then
        codesign --force --options runtime --timestamp --sign "$MACOS_APPLICATION_IDENTITY" "$1"
    else
        codesign --force --sign - "$1"
    fi
    codesign --verify --strict --all-architectures "$1"
}

for binary in pontia pontiad; do
    tar -xzf "$artifacts/$binary-aarch64-apple-darwin.tar.gz" -C "$stage/arm64" "$binary"
    tar -xzf "$artifacts/$binary-x86_64-apple-darwin.tar.gz" -C "$stage/x86_64" "$binary"
    path="$stage/universal/$binary"
    lipo -create "$stage/arm64/$binary" "$stage/x86_64/$binary" -output "$path"
    lipo "$path" -verify_arch arm64 x86_64
    sign_code "$path"
    install -m 755 "$source_dir/dispatch" "$support/bin/$binary"
done
tar -cf "$stage/scripts/binaries.tar" -C "$stage/universal" pontia pontiad
install -m 644 "$source_dir/install-binaries.pl" "$stage/scripts/"
install -m 755 "$source_dir/postinstall" "$stage/scripts/"
install -m 755 "$source_dir/activate" "$source_dir/uninstall.sh" "$support/"
install -m 644 "$source_dir/activate.plist" "$support/"
echo /Library/Pontia/bin > "$stage/root/private/etc/paths.d/pontia"

app="$stage/root/Applications/Pontia.app"
iconset="$stage/Pontia.iconset"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$iconset"
sed "s/@VERSION@/$version/g" "$source_dir/Info.plist" > "$app/Contents/Info.plist"
clang -arch arm64 -arch x86_64 -mmacosx-version-min=13.5 "$source_dir/launcher.c" -o "$app/Contents/MacOS/Pontia"
{
    echo '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024">'
    cat "$source_dir/../../assets/brand/logo.svg"
    echo '</svg>'
} > "$stage/icon.svg"
sips -s format png "$stage/icon.svg" --out "$stage/icon.png"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" "$stage/icon.png" --out "$iconset/icon_${size}x${size}.png"
    retina=$((size * 2))
    sips -z "$retina" "$retina" "$stage/icon.png" --out "$iconset/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Pontia.icns"
sign_code "$app"

pkgbuild --analyze --root "$stage/root" "$stage/bundles.plist"
plutil -replace 0.BundleIsRelocatable -bool NO "$stage/bundles.plist"
pkgbuild --root "$stage/root" --component-plist "$stage/bundles.plist" --ownership recommended --install-location / \
    --identifier dev.pontia.cli --version "$version" --scripts "$stage/scripts" "$stage/component.pkg"
cp -R "$source_dir/resources" "$stage/resources"
{
    echo '<svg xmlns="http://www.w3.org/2000/svg" width="288" height="288">'
    echo '<svg x="48" y="48" width="192" height="192">'
    cat "$source_dir/../../assets/brand/logo.svg"
    echo '</svg></svg>'
} > "$stage/background.svg"
sips -s format png -s dpiWidth 144 -s dpiHeight 144 "$stage/background.svg" --out "$stage/resources/pontia.png"
set -- --distribution "$source_dir/distribution.xml" --resources "$stage/resources" --package-path "$stage"
if [[ -n ${MACOS_INSTALLER_IDENTITY:-} ]]; then
    set -- "$@" --sign "$MACOS_INSTALLER_IDENTITY" --timestamp
fi
productbuild "$@" "$output"
if [[ -n ${MACOS_NOTARY_PROFILE:-} ]]; then
    xcrun notarytool submit "$output" --keychain-profile "$MACOS_NOTARY_PROFILE" --wait
    xcrun stapler staple "$output"
fi
