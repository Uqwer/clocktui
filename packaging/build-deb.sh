#!/usr/bin/env bash
# Build a Debian/Ubuntu .deb package for clocktui without requiring root or sudo.
#
# Usage:
#   packaging/build-deb.sh
#   DEB_REV=2 ARCH=amd64 packaging/build-deb.sh   # optional overrides
#
# Output:
#   target/debian/clocktui_<version>-<DEB_REV>_<arch>.deb

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

for cmd in cargo dpkg-deb dpkg-shlibdeps gzip install sha256sum; do
    if ! command -v "$cmd" >/dev/null 2>&1; then
        echo "error: required packaging tool '$cmd' not found" >&2
        exit 1
    fi
done

VERSION="$(grep -m1 -E '^version[[:space:]]*=[[:space:]]*"' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/')"
if [[ -z "$VERSION" ]]; then
    echo "error: could not read package version from Cargo.toml" >&2
    exit 1
fi

DEB_REV="${DEB_REV:-1}"
PKG_VERSION="${VERSION}-${DEB_REV}"
ARCH="${ARCH:-$(dpkg --print-architecture)}"
PKG_NAME="clocktui"

echo "==> Building release binary (version ${PKG_VERSION}, arch ${ARCH})..."
cargo build --release --locked

WORK_DIR="$(mktemp -d)"
trap 'rm -rf "$WORK_DIR"' EXIT

STAGE="$WORK_DIR/${PKG_NAME}-${PKG_VERSION}"
mkdir -p "$STAGE/DEBIAN" "$STAGE/usr/bin" "$STAGE/usr/share/man/man1" "$STAGE/usr/share/doc/${PKG_NAME}"

echo "==> Staging files..."
install -m 0755 target/release/clocktui "$STAGE/usr/bin/${PKG_NAME}"
gzip -9 -n -c packaging/clocktui.1 > "$STAGE/usr/share/man/man1/${PKG_NAME}.1.gz"
chmod 0644 "$STAGE/usr/share/man/man1/${PKG_NAME}.1.gz"
install -m 0644 README.md "$STAGE/usr/share/doc/${PKG_NAME}/README.md"
install -m 0644 docs/HOW_TO_USE.md "$STAGE/usr/share/doc/${PKG_NAME}/HOW_TO_USE.md"
install -m 0644 packaging/copyright "$STAGE/usr/share/doc/${PKG_NAME}/copyright"
install -d -m 0755 "$STAGE/usr/share/applications"
install -m 0644 packaging/clocktui.desktop "$STAGE/usr/share/applications/${PKG_NAME}.desktop"

# Debian changelog (compressed, version-synchronized with Cargo.toml).
cat > "$WORK_DIR/changelog" <<EOF
${PKG_NAME} (${PKG_VERSION}) unstable; urgency=medium

  * Package ${PKG_NAME} ${VERSION} for Debian/Ubuntu.

 -- Uqwer <91691619+Uqwer@users.noreply.github.com>  $(date -R)
EOF
gzip -9 -n -c "$WORK_DIR/changelog" > "$STAGE/usr/share/doc/${PKG_NAME}/changelog.Debian.gz"
chmod 0644 "$STAGE/usr/share/doc/${PKG_NAME}/changelog.Debian.gz"

echo "==> Computing exact shared-library dependencies via dpkg-shlibdeps..."
# Stub debian/control inside STAGE lets dpkg-shlibdeps treat binary as inside package root.
mkdir -p "$STAGE/debian"
cat > "$STAGE/debian/control" <<EOF
Source: ${PKG_NAME}

Package: ${PKG_NAME}
Architecture: ${ARCH}
Description: ${PKG_NAME} staging stub
 Generated during build
EOF
SHLIB_DEPENDS="$(cd "$STAGE" && dpkg-shlibdeps -O "usr/bin/${PKG_NAME}" | sed -n 's/^shlibs:Depends=//p')"
rm -rf "$STAGE/debian"
if [[ -z "$SHLIB_DEPENDS" ]]; then
    SHLIB_DEPENDS="libc6, libgcc-s1"
fi

cat > "$STAGE/DEBIAN/control" <<EOF
Package: ${PKG_NAME}
Version: ${PKG_VERSION}
Section: utils
Priority: optional
Architecture: ${ARCH}
Maintainer: Uqwer <91691619+Uqwer@users.noreply.github.com>
Depends: ${SHLIB_DEPENDS}
Recommends: pulseaudio-utils | pipewire-bin | alsa-utils
Homepage: https://github.com/Uqwer/clocktui
Description: Keyboard-first terminal clock, alarms, stopwatch, and timer TUI
 A terminal user interface (TUI) with a live clock on the right and a menu on
 the left for alarms, a stopwatch, and a countdown timer. Fully operable with
 arrow keys, Enter, and Space. Includes Immersive (fullscreen, block digits)
 and Simple (inline, monochrome, no-flash) UI modes, and plays chime alerts
 with terminal bell fallback.
EOF

OUT_DIR="$ROOT_DIR/target/debian"
mkdir -p "$OUT_DIR"
DEB_FILE="$OUT_DIR/${PKG_NAME}_${PKG_VERSION}_${ARCH}.deb"

echo "==> Building ${DEB_FILE}..."
find "$STAGE" -type d -exec chmod 0755 {} +
dpkg-deb --root-owner-group --build "$STAGE" "$DEB_FILE" >/dev/null

echo "==> Built package:"
ls -lh "$DEB_FILE"
sha256sum "$DEB_FILE"
