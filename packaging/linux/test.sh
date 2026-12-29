#!/bin/bash
# Installs each package from dist/ in a clean container, checks that its dependencies bring in every
# library the program opens while running, runs the self-test and takes a screenshot (target/dist-linux).
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
host() { if command -v cygpath >/dev/null; then cygpath -w "$1"; else echo "$1"; fi; }
export MSYS_NO_PATHCONV=1
mkdir -p "$root/target/dist-linux"

run() {
    local image=$1 kind=$2
    shift 2
    echo "== $kind on $image"
    docker run --rm -v "$(host "$root"):/src:ro" -v "$(host "$root/dist"):/out:ro" \
        -v "$(host "$root/target/dist-linux"):/work" "$@" "$image" bash /src/packaging/linux/in-test.sh "$kind" "${image%%:*}-${image##*:}"
}

run debian:12 deb
run ubuntu:22.04 deb
run fedora:latest rpm
run archlinux:latest arch
run debian:12 flatpak --privileged -v crate-flatpak:/var/lib/flatpak
