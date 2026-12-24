#
# spec file for package openqa-control-room
#
# Copyright (c) 2026 SUSE LLC
#
# All modifications and additions to the file contributed by third parties
# remain the property of their copyright owners, unless otherwise agreed
# upon. The license for this file, and modifications and additions to the
# file, is the same license as for the pristine package itself (unless the
# license for the pristine package is not an Open Source License, in which
# case the license is the MIT License). An "Open Source License" is a
# license that conforms to the Open Source Definition (Version 1.9)
# published by the Open Source Initiative.
#
# Please submit bugfixes or comments via https://github.com/okurz/openqa-control-room
#

Name:           openqa-control-room
Version:        0
Release:        0
Summary:        3D game for judging failed openQA jobs
License:        0BSD AND Apache-2.0 AND (Apache-2.0 WITH LLVM-exception) AND Bitstream-Vera AND BSD-2-Clause AND BSD-3-Clause AND BSL-1.0 AND CC0-1.0 AND CDLA-Permissive-2.0 AND ISC AND (LGPL-2.1-or-later) AND MIT AND MIT-0 AND NCSA AND Unicode-3.0 AND Unlicense AND Zlib
URL:            https://github.com/okurz/openqa-control-room
Source0:        %{name}-%{version}.tar.zst
Source1:        vendor.tar.zst
Source2:        %{name}.desktop

BuildRequires:  cargo
BuildRequires:  cargo-packaging
BuildRequires:  pkgconf-pkg-config
BuildRequires:  pkgconfig(alsa)
BuildRequires:  pkgconfig(libudev)
BuildRequires:  pkgconfig(wayland-client)
BuildRequires:  pkgconfig(x11)
BuildRequires:  pkgconfig(xkbcommon)
BuildRequires:  zstd
ExclusiveArch:  %{rust_tier1_arches}

# Runtime libraries linked or loaded with dlopen by winit, xkbcommon-dl,
# x11rb and wgpu.
Requires:       libvulkan.so.1()(64bit)
Requires:       libwayland-client.so.0()(64bit)
Requires:       libxkbcommon.so.0()(64bit)
Requires:       libxkbcommon-x11.so.0()(64bit)
Requires:       libX11.so.6()(64bit)
Requires:       libX11-xcb.so.1()(64bit)
Requires:       libXcursor.so.1()(64bit)
Requires:       libXi.so.6()(64bit)
Requires:       libxcb.so.1()(64bit)

%description
openQA Control Room is a 3D game in which players judge failed openQA jobs
blind, mark the evidence they used, and then rate the automated
investigation verdict they saw. Judgments stay local by default and can
optionally be published as a job comment.

The package contains the control-room data tool and the control-room-game
3D client.

%prep
%autosetup -p1 -a1

%build
%{cargo_build}

%check
# Linking the Bevy test binaries in parallel with debug info exceeds the
# memory of the aarch64 OBS workers.
unset LIBSSH2_SYS_USE_PKG_CONFIG
export CARGO_INCREMENTAL=0 CARGO_FEATURE_VENDORED=1
export CARGO_TARGET_DIR=%{_builddir}/%{buildsubdir}/target/
export RUSTFLAGS="%{?__rustflags} -Clink-arg=-Wl,-z,relro,-z,now -C debuginfo=0"
%{_bindir}/cargo test --offline --no-fail-fast -j1

%install
install -Dm755 target/release/control-room %{buildroot}%{_bindir}/control-room
install -Dm755 target/release/control-room-game %{buildroot}%{_bindir}/control-room-game
install -Dm644 %{SOURCE2} %{buildroot}%{_datadir}/applications/%{name}.desktop

%files
%license LICENSE game/assets/fonts/Hack-LICENSE.md
%doc README.md
%{_bindir}/control-room
%{_bindir}/control-room-game
%{_datadir}/applications/%{name}.desktop

%changelog
* Thu Dec 24 2026 okurz@suse.com
- Initial package for openQA Control Room
