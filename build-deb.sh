#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

APP=saphira-dustoff
APP_ID=com.sphiradevelopers.DustOff
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
ARCH=$(dpkg --print-architecture)
MAINTAINER=${MAINTAINER:-"Sphira Developers <developers@sphiradevelopers.invalid>"}
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
chmod 755 "$STAGE"

echo "Building $APP $VERSION ($ARCH)"
cargo build --release --locked 2>/dev/null || cargo build --release
BIN=target/release/$APP

install -Dm755 "$BIN" "$STAGE/usr/bin/$APP"
install -Dm644 "data/$APP_ID.desktop" "$STAGE/usr/share/applications/$APP_ID.desktop"
install -Dm644 "data/$APP_ID.metainfo.xml" "$STAGE/usr/share/metainfo/$APP_ID.metainfo.xml"
install -Dm644 "data/$APP_ID.policy" "$STAGE/usr/share/polkit-1/actions/$APP_ID.policy"
install -Dm644 "data/icons/$APP_ID.svg" "$STAGE/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"
install -Dm644 packaging/copyright "$STAGE/usr/share/doc/$APP/copyright"
for size in 48 64 128 256 512; do
    install -Dm644 "data/icons/hicolor/${size}x${size}/apps/$APP_ID.png" \
        "$STAGE/usr/share/icons/hicolor/${size}x${size}/apps/$APP_ID.png"
done

SHLIB_DIR=$(mktemp -d)
mkdir -p "$SHLIB_DIR/debian"
printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' "$APP" "$APP" > "$SHLIB_DIR/debian/control"
cp "$BIN" "$SHLIB_DIR/$APP"
LIB_DEPENDS=$(cd "$SHLIB_DIR" && dpkg-shlibdeps -O "$APP" 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
rm -rf "$SHLIB_DIR"
[ -n "$LIB_DEPENDS" ] || LIB_DEPENDS="libc6, libgtk-4-1 (>= 4.14), libadwaita-1-0 (>= 1.5)"

INSTALLED_SIZE=$(du -sk "$STAGE/usr" | cut -f1)
mkdir -p "$STAGE/DEBIAN"
cat > "$STAGE/DEBIAN/control" <<CONTROL
Package: $APP
Version: $VERSION
Section: utils
Priority: optional
Architecture: $ARCH
Maintainer: $MAINTAINER
Installed-Size: $INSTALLED_SIZE
Depends: $LIB_DEPENDS, pkexec | policykit-1
Description: Intelligent, safe system cleaner for Ubuntu
 Saphira DustOff finds caches, old logs, crash reports, leftover package
 settings, old Snap revisions and other junk that is safe to remove, and
 shows how much space it occupies before and after cleaning with live
 charts and insights.
 .
 Personal files, application settings and the Trash are never touched.
 Files in use are skipped, and every path is verified before removal.
 System items are removed only after administrator authorization.
CONTROL

cat > "$STAGE/DEBIAN/postinst" <<'POSTINST'
#!/bin/sh
set -e
if [ "$1" = "configure" ]; then
    command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
    command -v update-desktop-database >/dev/null && update-desktop-database -q /usr/share/applications || true
fi
exit 0
POSTINST
cat > "$STAGE/DEBIAN/postrm" <<'POSTRM'
#!/bin/sh
set -e
if [ "$1" = "remove" ] || [ "$1" = "purge" ]; then
    command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
    command -v update-desktop-database >/dev/null && update-desktop-database -q /usr/share/applications || true
fi
exit 0
POSTRM
chmod 755 "$STAGE/DEBIAN/postinst" "$STAGE/DEBIAN/postrm"

mkdir -p dist
OUT="dist/${APP}_${VERSION}_${ARCH}.deb"
dpkg-deb --root-owner-group -Zxz --build "$STAGE" "$OUT" >/dev/null
echo "Package ready: $OUT"
