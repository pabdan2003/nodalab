#!/bin/sh
# Build an isolated local preview. Keep the production app and file defaults intact.
set -eu
cd "$(dirname "$0")/.."
# Local preview only unless the explicit distribution gate passes. Never replace
# an installed application or leave old third-party binaries/notices in place.
APP="${NODALAB_RUST_APP_PATH:-dist/rust-preview/NODALAB.app}"
if [ -e "$APP" ] || [ -L "$APP" ]; then
  echo "Destination already exists; choose a fresh NODALAB_RUST_APP_PATH." >&2
  exit 1
fi
MANIFEST=desktop/Cargo.toml
case "${1:-}" in
  --distribution) MANIFEST=desktop/distribution/Cargo.toml; set -- --distribution --check-release ;;
  "") set -- ;;
  --check-release) set -- --check-release ;;
  *) echo "Usage: $0 [--check-release|--distribution]" >&2; exit 2 ;;
esac
NOTICE_STAGE=$(mktemp -d "${TMPDIR:-/tmp}/nodalab-rust-notices.XXXXXX")
trap 'rm -rf "$NOTICE_STAGE"' EXIT
RES="$APP/Contents/Resources"
BIN="$APP/Contents/MacOS/nodalab-desktop"
VERSION=$(sed -n 's/^version = "\(.*\)"$/\1/p' desktop/Cargo.toml | head -n 1)
cargo build --locked --release --manifest-path "$MANIFEST" --target-dir "${CARGO_TARGET_DIR:-desktop/target}" --message-format=json-render-diagnostics > "$NOTICE_STAGE/build.json"
set -- "$@" --build-log "$NOTICE_STAGE/build.json"
python3 scripts/package_rust_notices.py "$@" --binary "${CARGO_TARGET_DIR:-desktop/target}/release/nodalab-desktop" "$NOTICE_STAGE/Licenses"
if [ "$(uname -m)" = arm64 ]; then
  SOURCE_COMMIT=$(git rev-parse HEAD)
  if ! git diff --quiet HEAD --; then
    SOURCE_COMMIT="$SOURCE_COMMIT-dirty"
  fi
  python3 scripts/complete_rust_release_notices.py "$NOTICE_STAGE/Licenses" aarch64-apple-darwin "$SOURCE_COMMIT"
fi
mkdir -p "$APP/Contents/MacOS" "$RES"
install -m 755 "${CARGO_TARGET_DIR:-desktop/target}/release/nodalab-desktop" "$BIN"
cp assets/nodalab.icns "$RES/NODALAB.icns"
cp -R "$NOTICE_STAGE/Licenses" "$RES/Licenses"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>NODALAB</string>
<key>CFBundleDisplayName</key><string>NODALAB</string>
<key>CFBundleIdentifier</key><string>com.github.pabdan2003.nodalab.rust-preview</string>
<key>CFBundleExecutable</key><string>nodalab-desktop</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIconFile</key><string>NODALAB.icns</string>
<key>CFBundleShortVersionString</key><string>$VERSION</string>
<key>CFBundleVersion</key><string>43</string>
<key>NSHighResolutionCapable</key><true/>
<key>UTExportedTypeDeclarations</key><array>
<dict>
<key>UTTypeIdentifier</key><string>com.github.pabdan2003.nodalab.kpcb</string>
<key>UTTypeDescription</key><string>NODALAB PCB</string>
<key>UTTypeConformsTo</key><array><string>public.data</string></array>
<key>UTTypeTagSpecification</key><dict>
<key>public.filename-extension</key><array><string>kpcb</string></array>
<key>public.mime-type</key><string>application/x-nodalab-pcb</string>
</dict></dict></array>
<key>CFBundleDocumentTypes</key><array><dict>
<key>CFBundleTypeName</key><string>NODALAB PCB</string>
<key>CFBundleTypeRole</key><string>Editor</string>
<key>LSHandlerRank</key><string>Owner</string>
<key>CFBundleTypeExtensions</key><array><string>kpcb</string></array>
<key>LSItemContentTypes</key><array><string>com.github.pabdan2003.nodalab.kpcb</string></array>
</dict></array>
</dict></plist>
PLIST
# Icon Composer assets need Xcode 26 or later. Keep a static fallback
# for builders without the SDK and for older versions of macOS.
if ! xcrun --find actool >/dev/null 2>&1 \
    && [ -z "${DEVELOPER_DIR:-}" ] \
    && [ -d /Applications/Xcode.app/Contents/Developer ]; then
  export DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer
fi
XCODE_MAJOR=$(xcodebuild -version 2>/dev/null | sed -n 's/^Xcode \([0-9][0-9]*\).*/\1/p')
if [ "${XCODE_MAJOR:-0}" -ge 26 ] && xcrun --find actool >/dev/null 2>&1; then
  ICON_STAGE="$NOTICE_STAGE/icon"
  mkdir "$ICON_STAGE"
  xcrun actool assets/NODALABAppIcon.icon \
    --compile "$ICON_STAGE" \
    --app-icon NODALABAppIcon \
    --output-partial-info-plist "$ICON_STAGE/IconInfo.plist" \
    --enable-on-demand-resources NO \
    --development-region en \
    --target-device mac \
    --minimum-deployment-target 12.0 \
    --platform macosx
  test -s "$ICON_STAGE/Assets.car"
  cp "$ICON_STAGE/Assets.car" "$RES/"
  plutil -insert CFBundleIconName -string NODALABAppIcon "$APP/Contents/Info.plist"
  if [ -s "$ICON_STAGE/NODALABAppIcon.icns" ]; then
    mv "$ICON_STAGE/NODALABAppIcon.icns" "$RES/NODALABAppIcon.icns"
    rm "$RES/NODALAB.icns"
    plutil -replace CFBundleIconFile -string NODALABAppIcon "$APP/Contents/Info.plist"
  fi
else
  echo "Xcode 26 or later unavailable. Using the static macOS icon." >&2
fi
plutil -lint "$APP/Contents/Info.plist"
"$BIN" --check-mos
python3 -c 'import sys
from scripts.package_rust_notices import check_bundle_assets
check_bundle_assets(*sys.argv[1:])' "$APP" "$NOTICE_STAGE/Licenses"
codesign --force --sign - --timestamp=none "$APP"
codesign --verify --strict "$APP"
LINK_DEPS=$(otool -L "$BIN")
# otool prints the examined executable path before its library dependencies.
if printf '%s\n' "$LINK_DEPS" | tail -n +2 | grep -Ei 'Qt[A-Z]|libklayout|libkpex|libngspice|libpsp103|libiverilog|libvvp|libverilator|libyosys|libopenroad|libpython|libnodalab_engine|/opt/homebrew|/Users/'; then
  echo 'Unexpected external runtime dependency' >&2
  exit 1
fi
echo "Local QA: $APP"
