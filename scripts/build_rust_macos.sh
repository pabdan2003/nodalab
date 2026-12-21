#!/bin/sh
# Build an isolated local preview. Keep the production app and file defaults intact.
set -eu
cd "$(dirname "$0")/.."
# Local preview only unless the explicit distribution gate passes. Never replace
# an installed application or leave old third-party binaries/notices in place.
APP="${NODALAB_RUST_APP_PATH:-dist/rust-preview/NODALAB Rust.app}"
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
mkdir -p "$APP/Contents/MacOS" "$RES"
install -m 755 "${CARGO_TARGET_DIR:-desktop/target}/release/nodalab-desktop" "$BIN"
cp assets/nodalab.icns "$RES/NODALAB.icns"
cp -R "$NOTICE_STAGE/Licenses" "$RES/Licenses"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>NODALAB Rust</string>
<key>CFBundleDisplayName</key><string>NODALAB Rust</string>
<key>CFBundleIdentifier</key><string>com.github.pabdan2003.nodalab.rust-preview</string>
<key>CFBundleExecutable</key><string>nodalab-desktop</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIconFile</key><string>NODALAB.icns</string>
<key>CFBundleShortVersionString</key><string>$VERSION</string>
<key>CFBundleVersion</key><string>40</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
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
