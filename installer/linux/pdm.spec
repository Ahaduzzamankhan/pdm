# PDM RPM spec. Build from the repository root (see release.yml):
#   rpmbuild --define "_topdir $PWD/rpmbuild" --define "_version <version>" -bb installer/linux/pdm.spec
# SOURCES must contain: pdm, pdm-native-host, pdm-installer, pdm-installer-ui, pdm.desktop, icon.png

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
install -D -m 0755 %{_sourcedir}/pdm-installer %{buildroot}%{_bindir}/pdm-installer
install -D -m 0755 %{_sourcedir}/pdm-installer-ui %{buildroot}%{_bindir}/pdm-installer-ui
install -D -m 0644 %{_sourcedir}/pdm.desktop %{buildroot}%{_datadir}/applications/pdm.desktop
install -D -m 0644 %{_sourcedir}/icon.png %{buildroot}%{_datadir}/icons/hicolor/512x512/apps/pdm.png

%files
%{_bindir}/pdm
%{_bindir}/pdm-native-host
%{_bindir}/pdm-installer
%{_bindir}/pdm-installer-ui
%{_datadir}/applications/pdm.desktop
%{_datadir}/icons/hicolor/512x512/apps/pdm.png

%changelog
* Thu Dec 10 2026 PDM Contributors - %{_version}
- See CHANGELOG.md in the repository for release notes.
