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

# The default post-install stage runs the brp helpers. brp-strip only rewrites
# this binary to refresh its mtime, because Cargo already strips symbols
# (Cargo.toml sets `strip = "symbols"`), and the other helpers have no man
# pages or static archives to act on. Skipping the stage keeps the rpm payload
# byte-identical to the tarball and deb, and lets the mtime pin in %install
# survive into the package.
%global __spec_install_post %{nil}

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
# Install the documents here rather than through %doc/%license: those tags copy
# after %install and would stamp the target directories with the wall clock,
# which rpm 6 does not clamp to SOURCE_DATE_EPOCH.
install -Dm644 README.md %{buildroot}%{_datadir}/doc/devicelab-%{version}/README.md
install -Dm644 LICENSE %{buildroot}%{_datadir}/licenses/devicelab-%{version}/LICENSE
install -Dm644 NOTICE %{buildroot}%{_datadir}/licenses/devicelab-%{version}/NOTICE
# Pin every payload mtime to SOURCE_DATE_EPOCH; rpm 6 has no clamp support.
# Without this the payload records the wall clock and the package differs on
# every build of the same commit.
find %{buildroot} -exec touch -h -d "@%{devicelab_epoch}" {} +

%files
%dir %{_datadir}/doc/devicelab-%{version}
%{_datadir}/doc/devicelab-%{version}/README.md
%dir %{_datadir}/licenses/devicelab-%{version}
%{_datadir}/licenses/devicelab-%{version}/LICENSE
%{_datadir}/licenses/devicelab-%{version}/NOTICE
%{_bindir}/devicelab
%{_datadir}/applications/devicelab.desktop
%{_datadir}/icons/hicolor/256x256/apps/devicelab.png

%changelog
