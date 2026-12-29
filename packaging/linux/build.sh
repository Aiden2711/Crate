#!/bin/bash
# Builds the .deb, .rpm and Arch packages into dist/ with Docker; works from Linux or from Git Bash.
# The program is compiled once on Debian 11, so it runs on that glibc and anything newer.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
mkdir -p "$root/dist" "$root/target/dist-linux"
# Git Bash would rewrite container paths, and Docker needs Windows paths for the host side.
host() { if command -v cygpath >/dev/null; then cygpath -w "$1"; else echo "$1"; fi; }
export MSYS_NO_PATHCONV=1

run() {
    local image=$1 step=$2
    shift 2
    echo "== $step ($image)"
    docker run --rm -v "$(host "$root"):/src:ro" -v "$(host "$root/dist"):/out" \
        -v "$(host "$root/target/dist-linux"):/work" \
        -v crate-cargo-registry:/usr/local/cargo/registry -v crate-target-bullseye:/target \
        "$@" "$image" bash /src/packaging/linux/in-container.sh "$step"
}

run rust:1-bullseye compile
# Debian 11 is out of support and its servers drop files, so packing uses Debian 12.
run debian:12 deb-rpm
run archlinux:latest arch
# Flatpak sandboxes programs with kernel features a plain container does not allow, hence --privileged.
run debian:12 flatpak --privileged -v crate-flatpak:/var/lib/flatpak
ls -l "$root"/dist
