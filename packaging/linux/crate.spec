# Packs the already compiled tree in %{stage}; see in-container.sh.
%global debug_package %{nil}
%global __strip /bin/true

Name:       crate-editor
Version:    %{ver}
Release:    1
Summary:    Lightweight text editor modelled on Kate
License:    (MIT OR Apache-2.0) AND LGPL-3.0-or-later AND LGPL-2.0-or-later
BuildArch:  x86_64
# Libraries the window system code opens while running, which rpm cannot see in the program.
Requires:   libX11 libX11-xcb libXcursor libXi libXrandr libxcb
Requires:   libxkbcommon libxkbcommon-x11 libwayland-client libwayland-cursor
Requires:   dejavu-sans-fonts dejavu-sans-mono-fonts
Recommends: git xdg-desktop-portal

%description
Crate is a small, fast text editor written in Rust, with an interface that follows Kate's.

%install
cp -a %{stage}/. %{buildroot}/

%files
/usr/bin/crate
/usr/share/applications/crate.desktop
/usr/share/icons/hicolor/512x512/apps/crate.png
/usr/share/metainfo/crate.metainfo.xml
/usr/share/licenses/crate-editor
