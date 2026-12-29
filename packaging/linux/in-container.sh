#!/bin/bash
# The steps of build.sh that run inside a container. /src is the project (read only), /out is dist/,
# /work holds what one step hands to the next.
set -euo pipefail
# The freedesktop runtime the Flatpak asks for.
runtime=25.08
version=$(sed -n 's/^version = "\(.*\)"/\1/p' /src/Cargo.toml)

# Fills the directory given with the files to install, under usr/.
stage() {
    local root=$1
    install -Dm755 /work/crate "$root/usr/bin/crate"
    install -Dm644 /src/assets/icons/crate.png "$root/usr/share/icons/hicolor/512x512/apps/crate.png"
    sed 's/^Exec=.*/Exec=crate %F/' /src/assets/crate.desktop >"$root.desktop"
    install -Dm644 "$root.desktop" "$root/usr/share/applications/crate.desktop"
    sed "s/@ID@/crate/g; s/@VERSION@/$version/; s/@DATE@/$(date +%F)/" /src/packaging/linux/crate.metainfo.xml >"$root.xml"
    install -Dm644 "$root.xml" "$root/usr/share/metainfo/crate.metainfo.xml"
    local licenses="$root/usr/share/licenses/crate-editor" a=/src/crates/crate-app/assets
    install -Dm644 $a/icons/LICENSE.md "$licenses/icons-LICENSE.md"
    local own
    for own in LICENSE-MIT LICENSE-APACHE THIRD-PARTY.md LICENSES/LGPL-3.0-or-later.txt LICENSES/GPL-3.0.txt; do
        install -Dm644 "/src/$own" "$licenses/${own##*/}"
    done
    local f
    for f in LICENSE.md CREDITS.txt LGPL-2.0-or-later.txt; do
        install -Dm644 "$a/i18n/$f" "$licenses/translations-$f"
    done
    rm "$root.desktop" "$root.xml"
}

case $1 in
compile)
    export CARGO_TARGET_DIR=/target
    cd /src
    cargo test --release --locked 2>&1 | grep -E "^(error|warning)|test result|FAILED|panicked"
    cargo build --release --locked -p crate-app
    cp /target/release/Crate /work/crate
    echo "needs glibc $(objdump -T /work/crate | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1)"
    ;;
deb-rpm)
    apt-get update -qq && apt-get install -y -qq rpm binutils >/dev/null
    stage /tmp/deb
    glibc=$(objdump -T /work/crate | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1 | cut -d_ -f2)
    mkdir -p /tmp/deb/DEBIAN /tmp/deb/usr/share/doc/crate-editor
    cp /tmp/deb/usr/share/licenses/crate-editor/* /tmp/deb/usr/share/doc/crate-editor/
    rm -r /tmp/deb/usr/share/licenses
    cat >/tmp/deb/DEBIAN/control <<EOF
Package: crate-editor
Version: $version-1
Architecture: amd64
Maintainer: Crate developers
Section: editors
Priority: optional
Installed-Size: $(du -sk /tmp/deb/usr | cut -f1)
Depends: libc6 (>= $glibc), libgcc-s1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxrandr2, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libwayland-cursor0, fonts-dejavu-core
Recommends: git, xdg-desktop-portal
Description: Lightweight text editor modelled on Kate
 Crate is a small, fast text editor written in Rust, with an interface that follows Kate's.
EOF
    dpkg-deb --build --root-owner-group /tmp/deb "/out/crate-editor_${version}-1_amd64.deb"
    stage /tmp/rpm
    rpmbuild -bb --define "ver $version" --define "stage /tmp/rpm" --define "_rpmdir /tmp/rpms" \
        /src/packaging/linux/crate.spec >/tmp/rpmbuild.log 2>&1 || { cat /tmp/rpmbuild.log; exit 1; }
    cp /tmp/rpms/x86_64/*.rpm /out/
    ;;
arch)
    pacman -Sy --noconfirm --needed fakeroot binutils >/dev/null
    useradd -m builder
    mkdir /tmp/pkg && cp /src/packaging/linux/PKGBUILD /tmp/pkg/
    stage /tmp/stage
    chown -R builder /tmp/pkg /tmp/stage
    cd /tmp/pkg
    su builder -c "CRATE_VERSION=$version CRATE_STAGE=/tmp/stage makepkg --nodeps --noconfirm" >/dev/null
    cp /tmp/pkg/*.pkg.tar.zst /out/
    ;;
flatpak)
    apt-get update -qq && apt-get install -y -qq flatpak elfutils >/dev/null
    flatpak remote-add --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
    flatpak install -y --noninteractive flathub "org.freedesktop.Platform//$runtime" >/dev/null
    # A placeholder ID: publishing on Flathub needs one tied to a domain or a code host you control.
    id=local.crate.Crate
    # The program is already compiled, so the runtime also stands in for the build kit.
    flatpak build-init /tmp/app $id org.freedesktop.Platform org.freedesktop.Platform "$runtime"
    stage /tmp/stage
    cp -a /tmp/stage/usr/. /tmp/app/files/
    share=/tmp/app/files/share
    sed -i "s/^Icon=.*/Icon=$id/" $share/applications/crate.desktop
    mv $share/applications/crate.desktop $share/applications/$id.desktop
    mv $share/icons/hicolor/512x512/apps/crate.png $share/icons/hicolor/512x512/apps/$id.png
    sed "s/@ID@/$id/g" /src/packaging/linux/crate.metainfo.xml |
        sed "s/@VERSION@/$version/; s/@DATE@/$(date +%F)/" >$share/metainfo/$id.metainfo.xml
    rm $share/metainfo/crate.metainfo.xml
    # An editor opens whatever the user points it at, so it sees the whole file system.
    flatpak build-finish /tmp/app --command=crate --share=ipc --socket=wayland --socket=fallback-x11 --filesystem=host
    flatpak build-export /tmp/repo /tmp/app >/dev/null
    flatpak build-bundle /tmp/repo "/out/crate-$version-x86_64.flatpak" $id \
        --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo
    ;;
*)
    echo "unknown step $1" >&2
    exit 2
    ;;
esac
