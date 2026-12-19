#!/usr/bin/env bash
set -euo pipefail
app=DiskMap
tag=v$(node -p "require('./tauri.conf.json').version")
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]]
if [[ ${GITHUB_REF_TYPE:-} == tag ]]; then [[ "$GITHUB_REF_NAME" == "$tag" ]]; fi
out="$PWD/release"
dest="$PWD/target/package/$app"
mkdir -p "$out" "$dest"
test -x "target/release/$app"
cp LICENSE README*.md "$dest/"
cp -R docs "$dest/"
cp target/THIRD-PARTY.txt "$dest/DEPENDENCIES.txt"
case "$(uname -s)/$(uname -m)" in
 Linux/x86_64)
   cp "target/release/$app" "$dest/"
   archive="$app-$tag-linux-x64.tar.gz"
   tar -czf "$out/$archive" -C target/package "$app"
   tar -tzf "$out/$archive" | grep -x "$app/$app"
   ;;
 Darwin/arm64|Darwin/x86_64)
   bundle="$dest/$app.app"
   mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
   cp "target/release/$app" "$bundle/Contents/MacOS/"
   mkdir -p target/DiskMap.iconset
   for side in 16 32 128 256;do
     sips -z "$side" "$side" icons/icon.png --out "target/DiskMap.iconset/icon_${side}x${side}.png"
     if [[ $side != 256 ]];then
       sips -z "$((side*2))" "$((side*2))" icons/icon.png --out "target/DiskMap.iconset/icon_${side}x${side}@2x.png"
     fi
   done
   iconutil --convert icns target/DiskMap.iconset --output "$bundle/Contents/Resources/DiskMap.icns"
   cat > "$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleName</key><string>$app</string>
<key>CFBundleExecutable</key><string>$app</string>
<key>CFBundleIconFile</key><string>DiskMap</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIdentifier</key><string>io.github.yemuysy.diskmap</string>
<key>CFBundleShortVersionString</key><string>${tag#v}</string>
<key>CFBundleVersion</key><string>${tag#v}</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
   plutil -lint "$bundle/Contents/Info.plist"
   codesign --force --sign - "$bundle"
   codesign --verify --strict "$bundle"
   archive="$app-$tag-macOS-$(uname -m).zip"
   ditto -c -k --keepParent "$dest" "$out/$archive"
   unzip -tq "$out/$archive"
   ;;
 *) exit 2;;
esac
(cd "$out"; shasum -a 256 "$archive" > "$archive.sha256")
