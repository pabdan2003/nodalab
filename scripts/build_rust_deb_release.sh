#!/usr/bin/env bash
set -euo pipefail
arch="$(dpkg --print-architecture)"
version=${NODALAB_VERSION:-$(sed -n 's/^version = "\(.*\)"$/\1/p' desktop/Cargo.toml | head -1)}
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+([.-][A-Za-z0-9.-]+)?$ ]]
root="$PWD"
out="$root/release-output"
audit="$root/audit"
mkdir -p "$out" "$audit"
bin="$root/desktop/target/release/nodalab-desktop"
test -x "$bin"
host="$(rustc -vV | awk '/^host:/{print $2}')"
case "$arch:$host" in
  amd64:x86_64-unknown-linux-gnu|arm64:aarch64-unknown-linux-gnu) ;;
  *) echo "Unexpected target $arch:$host"; exit 1 ;;
esac
cargo metadata --format-version 1 --locked --manifest-path desktop/Cargo.toml --filter-platform "$host" >/dev/null
python3 scripts/package_rust_notices.py --binary "$bin" --build-log audit/build.json audit/notices
python3 scripts/complete_rust_release_notices.py audit/notices "$host" "$(git rev-parse HEAD)"
pkg="$(mktemp -d)"
trap 'rm -rf "$pkg"' EXIT
install -Dm755 "$bin" "$pkg/usr/bin/nodalab"
install -Dm644 LICENSE "$pkg/usr/share/doc/nodalab/copyright"
cp -R audit/notices "$pkg/usr/share/doc/nodalab/Licenses"
mkdir -p "$pkg/usr/share/doc/nodalab/third-party-sources"
for crate in faer-0.24.4 read-fonts-0.22.7 drm-fourcc-2.2.0; do
    src="$(find "${CARGO_HOME:-$HOME/.cargo}/registry/cache" -name "$crate.crate" -print -quit)"
    test -n "$src"
    install -m644 "$src" "$pkg/usr/share/doc/nodalab/third-party-sources/"
done
install -Dm644 nodalab/assets/nodalab.png "$pkg/usr/share/icons/hicolor/256x256/apps/nodalab.png"
install -Dm644 assets/nodalab-circuit.png "$pkg/usr/share/icons/hicolor/256x256/mimetypes/application-x-nodalab-circuit.png"
install -Dm644 assets/nodalab-pcb.png "$pkg/usr/share/icons/hicolor/256x256/mimetypes/application-x-nodalab-pcb.png"
install -Dm644 docs/img/nodalab-banner.png "$pkg/usr/share/doc/nodalab/banner.png"
mkdir -p "$pkg/usr/share/applications" "$pkg/usr/share/mime/packages" "$pkg/DEBIAN"
cat > "$pkg/usr/share/applications/nodalab.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=NODALAB
Comment=Electronic circuit simulation and PCB design
Exec=nodalab %f
Icon=nodalab
MimeType=application/x-nodalab-circuit;application/x-nodalab-pcb;
Terminal=false
Categories=Education;Science;Engineering;
EOF
cat > "$pkg/usr/share/mime/packages/nodalab.xml" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-nodalab-circuit">
    <comment>NODALAB schematic</comment>
    <glob pattern="*.csin"/>
  </mime-type>
  <mime-type type="application/x-nodalab-pcb">
    <comment>NODALAB PCB</comment>
    <glob pattern="*.kpcb"/>
  </mime-type>
</mime-info>
EOF
mkdir -p "$pkg/debian"
cat > "$pkg/debian/control" <<'EOF'
Source: nodalab
Section: science
Priority: optional
Maintainer: Pablo Alfaro <pabdan2003@users.noreply.github.com>

Package: nodalab
Architecture: any
Description: Electronic design automation
EOF
linked="$(cd "$pkg" && dpkg-shlibdeps -O -eusr/bin/nodalab | sed 's/^shlibs:Depends=//')"
rm -r "$pkg/debian"
test -n "$linked"
cat > "$pkg/DEBIAN/control" <<EOF
Package: nodalab
Version: $version
Architecture: $arch
Section: science
Priority: optional
Maintainer: Pablo Alfaro <pabdan2003@users.noreply.github.com>
Depends: $linked, libx11-6, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-cursor0, libxcursor1, libxi6, libxrandr2, libxcb1, libgl1, libegl1, libvulkan1, libfontconfig1, shared-mime-info, xdg-desktop-portal
Recommends: mesa-vulkan-drivers, libgl1-mesa-dri, xdg-desktop-portal-gtk
Description: NODALAB electronic design automation
 Native Rust desktop for schematic simulation, PCB and microelectronics.
EOF
desktop-file-validate "$pkg/usr/share/applications/nodalab.desktop"
test -s "$pkg/usr/share/doc/nodalab/Licenses/inventory.json"
dpkg-deb --build --root-owner-group "$pkg" "$out/NODALAB-$version-Linux-$arch.deb"
dpkg-deb --info "$out/NODALAB-$version-Linux-$arch.deb"
dpkg-deb --contents "$out/NODALAB-$version-Linux-$arch.deb" | grep -E 'usr/bin/nodalab|icons/.*/apps/nodalab.png|Licenses/inventory.json'
