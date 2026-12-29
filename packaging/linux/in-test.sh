#!/bin/bash
# The part of test.sh that runs inside a container.
set -euo pipefail
kind=$1 label=$2

case $kind in
deb | flatpak) apt-get update -qq ;;
esac

case $kind in
deb) apt-get install -y -qq --no-install-recommends /out/*.deb >/dev/null 2>&1 ;;
rpm) dnf install -y -q --setopt=install_weak_deps=False /out/*.rpm >/dev/null ;;
arch) pacman -Syu --noconfirm >/dev/null && pacman -U --noconfirm /out/*.pkg.tar.zst >/dev/null ;;
flatpak)
    apt-get install -y -qq flatpak xvfb xauth dbus imagemagick >/dev/null 2>&1
    flatpak install -y --noninteractive /out/*.flatpak >/dev/null
    ;;
esac

# Before any test tool can pull in more: everything the program opens must already be here.
if [ "$kind" != flatpak ]; then
    missing=""
    for lib in libX11.so.6 libX11-xcb.so.1 libXcursor.so.1 libXi.so.6 libXrandr.so.2 libxcb.so.1 libxkbcommon.so.0 \
        libxkbcommon-x11.so.0 libwayland-client.so.0 libwayland-cursor.so.0; do
        ldconfig -p | grep -q "$lib " || missing="$missing $lib"
    done
    ldd /usr/bin/crate | grep "not found" && exit 1
    echo "missing libraries:${missing:- none}"
    [ -z "$missing" ]
fi

case $kind in
deb) apt-get install -y -qq --no-install-recommends xvfb xauth imagemagick >/dev/null 2>&1 ;;
rpm) dnf install -y -q xorg-x11-server-Xvfb xorg-x11-xauth ImageMagick >/dev/null ;;
arch) pacman -S --noconfirm --needed xorg-server-xvfb xorg-xauth imagemagick >/dev/null ;;
esac

printf '# Sample\ndef greet(name):\n    return "hello " + name  # a comment\n' >/home/sample.py
program="crate"
[ "$kind" = flatpak ] && program="dbus-run-session -- flatpak run local.crate.Crate"

export LANG=C.UTF-8
cat >/tmp/drive.sh <<EOF
$program --self-test
$program --new /home/sample.py >/tmp/run.log 2>&1 &
sleep 6
import -window root /work/shot-$kind-$label.png
EOF
timeout 90 xvfb-run -a -s "-screen 0 1280x800x24" bash /tmp/drive.sh 2>&1 | grep -E "SELF_TEST|rror|panic" || { echo "self-test printed nothing"; cat /tmp/run.log; exit 1; }
grep -iE "panic|error" /tmp/run.log | head -3 || true
