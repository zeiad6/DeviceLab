# RPM spec for DeviceLab. `scripts/package/package-linux.sh` substitutes
# @VERSION@ and builds it with the portable tarball as Source0.
Name:           devicelab
Version:        @VERSION@
Release:        1%{?dist}
Summary:        Hardware inspection and evidence-backed diagnostics
License:        Apache-2.0
URL:            https://zeidexsoft.com
Source0:        devicelab-%{version}-linux-%{_arch}.tar.gz
BuildArch:      %{_arch}
Requires:       glibc

%description
DeviceLab inspects the hardware of a machine, runs bounded diagnostics, and
writes reports whose evidence is hashed and can be verified later. It is a
command line tool with a local, read-only operator console.

Developed by ZeidexSoft.

%prep
%setup -q -n devicelab-%{version}-linux-%{_arch}

%install
install -Dm755 devicelab %{buildroot}%{_bindir}/devicelab
install -Dm644 share/devicelab.desktop %{buildroot}%{_datadir}/applications/devicelab.desktop
install -Dm644 share/devicelab.png %{buildroot}%{_datadir}/icons/hicolor/256x256/apps/devicelab.png

%files
%license LICENSE NOTICE
%doc README.md
%{_bindir}/devicelab
%{_datadir}/applications/devicelab.desktop
%{_datadir}/icons/hicolor/256x256/apps/devicelab.png

%changelog
