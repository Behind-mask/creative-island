#!/bin/bash
# Makes the package for Debian, Ubuntu, Mint and the like, of a program that is already built:
#   python3 packaging/licences.py x86_64-unknown-linux-gnu THIRD-PARTY-LICENCES.txt
#   packaging/linux/deb.sh dist
set -euo pipefail
umask 022
OUT=$(realpath -m "${1:-dist}")
cd "$(dirname "$0")/../.."
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
TOP=$(mktemp -d)
trap 'rm -rf "$TOP"' EXIT
P=$TOP/pkg

install -Dm755 target/release/creative-island "$P/usr/bin/creative-island"
install -Dm644 packaging/linux/creative-island.desktop -t "$P/usr/share/applications"
for n in 48 64 128 256; do
  install -Dm644 packaging/icons/$n.png "$P/usr/share/icons/hicolor/${n}x$n/apps/creative-island.png"
done
DOC=$P/usr/share/doc/creative-island
install -d "$DOC"
{
  printf 'creative-island %s\nhttps://github.com/Behind-mask/creative-island\n\n' "$VERSION"
  cat LICENSE
  printf '\nThe libraries that are built in, and their licences: THIRD-PARTY-LICENCES.txt.gz\n'
  printf 'Terms of use and privacy policy: TERMS.md and PRIVACY.md at the address above.\n'
} > "$DOC/copyright"
gzip -9n < THIRD-PARTY-LICENCES.txt > "$DOC/THIRD-PARTY-LICENCES.txt.gz"
chmod 644 "$DOC"/*

# which version of the C library the program needs
mkdir -p "$TOP/debian" "$P/DEBIAN"
touch "$TOP/debian/control"
LIBS=$(cd "$TOP" && dpkg-shlibdeps -O pkg/usr/bin/creative-island 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
[ -n "$LIBS" ] || { echo "dpkg-shlibdeps says nothing" >&2; exit 1; }

# (the X11 libraries are opened when it runs: nothing else names them)
cat > "$P/DEBIAN/control" <<EOF
Package: creative-island
Version: $VERSION
Architecture: amd64
Section: utils
Priority: optional
Maintainer: Behind-mask <Behind-mask@users.noreply.github.com>
Homepage: https://github.com/Behind-mask/creative-island
Installed-Size: $(du -sk --exclude=DEBIAN "$P" | cut -f1)
Depends: $LIBS, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxkbcommon-x11-0, libxrandr2
Recommends: curl, pulseaudio-utils, zenity | kdialog
Suggests: ffmpeg, mpv, tesseract-ocr
Description: pill at the top of the screen for music, timers and meetings
 creative-island shows what is playing, a timer, the volume and the next
 meeting in a small pill at the top of the screen. It opens into pages for
 the calendar, tasks, notes, weather, system controls and more, and brings
 a dock, a search field and widgets that can be turned on.
EOF
mkdir -p "$OUT"
dpkg-deb --root-owner-group --build "$P" "$OUT/creative-island_${VERSION}_amd64.deb"
