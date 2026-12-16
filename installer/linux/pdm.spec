# PDM RPM. Build: rpmbuild -bb installer/linux/pdm.spec (see release.yml).
# SOURCES: pdm, pdm-native-host, pdm-cli, pdm.desktop, icon.png

Name:           pdm
Version:        %{_version}
Release:        1%{?dist}
Summary:        PDM - Public Download Manager
License:        MIT
URL:            https://github.com/Ahaduzzamankhan/pdm
BuildArch:      x86_64

%description
PDM is a fast native desktop download manager with multi-connection
downloads, resume, queues and automatic updates.

%install
install -D -m 0755 %{_sourcedir}/pdm %{buildroot}%{_bindir}/pdm
install -D -m 0755 %{_sourcedir}/pdm-native-host %{buildroot}%{_bindir}/pdm-native-host
install -D -m 0755 %{_sourcedir}/pdm-cli %{buildroot}%{_bindir}/pdm-cli
install -D -m 0644 %{_sourcedir}/pdm.desktop %{buildroot}%{_datadir}/applications/pdm.desktop
install -D -m 0644 %{_sourcedir}/icon.png %{buildroot}%{_datadir}/icons/hicolor/512x512/apps/pdm.png

%pre
# Force-close running PDM before upgrade replaces binaries.
for name in pdm pdm-native-host; do
  for pid in $(pgrep -x "$name" 2>/dev/null || true); do kill -TERM "$pid" 2>/dev/null || true; done
done
sleep 1
pkill -9 -x pdm 2>/dev/null || true
pkill -9 -x pdm-native-host 2>/dev/null || true

%files
%{_bindir}/pdm
%{_bindir}/pdm-native-host
%{_bindir}/pdm-cli
%{_datadir}/applications/pdm.desktop
%{_datadir}/icons/hicolor/512x512/apps/pdm.png

%changelog
* Thu Dec 10 2026 PDM Contributors - %{_version}
- See CHANGELOG.md in the repository for release notes.
