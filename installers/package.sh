#!/bin/bash
set -euo pipefail
profile=${1:-release}
case "$profile" in
    release|fast) ;;
    *) echo "Expected release or fast" >&2; exit 2 ;;
esac
mkdir -p dist
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
build="$PWD/target/$profile"
os=$(uname)
arch=$(uname -m)
if [[ ${CARGO_BUILD_TARGET:-} == aarch64-apple-darwin ]]; then
    build="$PWD/target/$CARGO_BUILD_TARGET/$profile"
    arch=arm64
elif [[ ${CARGO_BUILD_TARGET:-} == x86_64-apple-darwin ]]; then
    build="$PWD/target/$CARGO_BUILD_TARGET/$profile"
    arch=x86_64
fi
if [[ $os == Darwin ]]; then
    # Bundle and package versions are numeric. Keep the release name in the app.
    versions=$(cargo metadata --locked --no-deps --format-version 1 | python3 -c '
import json, sys
workspace = json.load(sys.stdin)
print(next(p["version"] for p in workspace["packages"] if p["name"] == "mewsynthvx"),
      workspace["metadata"]["mewsynthvx"]["version-name"])
')
    read -r bundle_version version_name <<< "$versions"
    lipo "$build/mewsynthvx-cli" -verify_arch "$arch"
    lipo "$build/mewsynthvx" -verify_arch "$arch"
    lipo "$build/std-resources/r1/libr1_llsm2.dylib" -verify_arch "$arch"
    app="$stage/standalone/Applications/MewSynthVX.app/Contents"
    plugins="$stage/vst3/Library/Audio/Plug-Ins/VST3"
    bin=MacOS
    ext=dylib
    plist() {
        cat > "$1/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>io.github.morpheus799.mewsynthvx.$2</string>
<key>CFBundleName</key><string>$3</string>
<key>CFBundleExecutable</key><string>$3</string>
<key>CFBundleShortVersionString</key><string>$bundle_version</string>
<key>CFBundleVersion</key><string>$bundle_version</string>
<key>CFBundleGetInfoString</key><string>$3 $version_name</string>
<key>CFBundlePackageType</key><string>$4</string>
<key>NSHighResolutionCapable</key><true/>
<key>CFBundleIconFile</key><string>MewSynthVX.icns</string>
<key>NSMicrophoneUsageDescription</key><string>Record audio into a project.</string>
</dict></plist>
EOF
    }
    mkdir -p "$app/MacOS" "$app/Resources" "$stage/icon.iconset"
    for size in 16 32 128 256 512; do
        sips -z "$size" "$size" assets/branding/app-icon.png --out "$stage/icon.iconset/icon_${size}x$size.png"
        sips -z "$((size*2))" "$((size*2))" assets/branding/app-icon.png --out "$stage/icon.iconset/icon_${size}x$size@2x.png"
    done
    iconutil -c icns "$stage/icon.iconset" -o "$app/Resources/MewSynthVX.icns"
    plist "$app" editor MewSynthVX APPL
    cp "$build/mewsynthvx" "$app/MacOS/MewSynthVX"
    cp "$build/mewsynthvx-cli" "$app/MacOS/"
    codesign --force -s - "$app/MacOS/mewsynthvx-cli"
    cp -R "$build/std-resources" "$app/Resources/"
    cp LICENSE THIRD-PARTY-NOTICES.txt "$app/Resources/"
    codesign --force -s - "$app/Resources/std-resources/r1/libr1_llsm2.dylib"
    codesign --force --deep -s - "$stage/standalone/Applications/MewSynthVX.app"
else
    plugins="$stage/vst3"
    cargo build --profile "$profile" --locked -p mewsynthvx_phone_helper --target x86_64-pc-windows-gnu
    helper="$PWD/target/x86_64-pc-windows-gnu/$profile/mewsynthvx-phone-helper.exe"
    bin=x86_64-linux
    ext=so
    mkdir -p "$stage/standalone"
    cp "$helper" "$stage/standalone/"
    cp -R "$build/mewsynthvx" "$build/mewsynthvx-cli" "$build/std-resources" assets/branding/app-icon.png LICENSE THIRD-PARTY-NOTICES.txt "$stage/standalone/"
fi
for type in plugin ara; do
    name="MewSynthVX Plugin"
    if [[ $type == ara ]]; then name="MewSynthVX ARA"; fi
    bundle="$plugins/$name.vst3"
    mkdir -p "$bundle/Contents/$bin" "$bundle/Contents/Resources"
    cp LICENSE THIRD-PARTY-NOTICES.txt "$bundle/Contents/Resources/"
    if [[ $os == Linux ]]; then cp "$helper" "$bundle/Contents/Resources/"; fi
    cp -R "$build/std-resources" "$bundle/Contents/Resources/"
    lib="$build/libmewsynthvx_${type}_vst3.$ext"
    if [[ $os == Darwin ]]; then
        lipo "$lib" -verify_arch "$arch"
        cp "$lib" "$bundle/Contents/$bin/$name"
        plist "$bundle/Contents" "$type" "$name" BNDL
        cp "$app/Resources/MewSynthVX.icns" "$bundle/Contents/Resources/"
        codesign --force -s - "$bundle/Contents/Resources/std-resources/r1/libr1_llsm2.dylib"
        codesign --force --deep -s - "$bundle"
        nm -gU "$bundle/Contents/$bin/$name" | grep ' _GetPluginFactory$'
    else
        cp "$lib" "$bundle/Contents/$bin/$name.so"
        nm -D "$lib" | grep ' GetPluginFactory$'
        if ldd "$lib" | grep 'not found'; then exit 1; fi
    fi
done
if [[ $os == Darwin ]]; then
    for component in standalone vst3; do
        pkgbuild --root "$stage/$component" --identifier "io.github.morpheus799.mewsynthvx.$component" \
            --version "$bundle_version" --install-location / "$stage/$component.pkg"
    done
    productbuild --distribution installers/distribution.xml --package-path "$stage" "dist/MewSynthVX-macos-$arch.pkg"
    installer -showChoiceChangesXML -pkg "dist/MewSynthVX-macos-$arch.pkg" -target CurrentUserHomeDirectory
else
    out=dist/MewSynthVX-linux-x86_64.run
    cat installers/linux.sh > "$out"
    tar -czf - -C "$stage" standalone vst3 >> "$out"
    chmod +x "$out"
    HOME="$stage/home" bash "$out" --both
    HOME="$stage/home" bash "$out" --update
fi
