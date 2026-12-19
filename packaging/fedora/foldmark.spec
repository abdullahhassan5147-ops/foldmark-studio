# Fedora RPM spec for Foldmark Studio — PREPARED, NOT YET BUILT OR TESTED.
# Do not advertise Fedora support until this builds with rpmbuild on a
# current Fedora, installs/removes cleanly, and the binary runs offline.
# Zero external crates: the build needs no network (cargo --offline).
#
# Build (on Fedora):
#   sudo dnf install rust cargo rpm-build
#   spectool -g -R packaging/fedora/foldmark.spec   # or place the source
#                                                   # zip in ~/rpmbuild/SOURCES
#   rpmbuild -ba packaging/fedora/foldmark.spec

%global crate foldmark

Name:           foldmark
Version:        10.2.0
Release:        1%{?dist}
Summary:        Local-first context packages for AI chats (offline, no telemetry)
License:        MIT
URL:            https://github.com/abdullahhassan5147-ops/foldmark-studio
Source0:        %{url}/releases/download/v%{version}/foldmark-studio-%{version}-source.zip

BuildRequires:  rust
BuildRequires:  cargo
# Optional at runtime only: pdftoppm/tesseract for the OCR path.
Recommends:     poppler-utils
Recommends:     tesseract

%description
Foldmark Studio indexes your folders locally and produces cited,
token-budgeted context packages for any AI chat. No account, no cloud,
no telemetry; the daemon binds 127.0.0.1 only. Convert, Optimize and
Goal modes with preservation receipts.

%prep
%autosetup -n foldmark-studio-%{version}

%build
cargo build --release --offline -p foldmark

%install
install -D -m 0755 target/release/foldmark %{buildroot}%{_bindir}/foldmark
install -D -m 0644 README.md %{buildroot}%{_docdir}/%{name}/README.md
install -D -m 0644 PRIVACY.md %{buildroot}%{_docdir}/%{name}/PRIVACY.md
install -D -m 0644 LICENSE %{buildroot}%{_licensedir}/%{name}/LICENSE

%check
# Full test suite is run in CI; keep the RPM build hermetic and fast.
%{buildroot}%{_bindir}/foldmark version

%files
%{_bindir}/foldmark
%{_docdir}/%{name}/README.md
%{_docdir}/%{name}/PRIVACY.md
%license %{_licensedir}/%{name}/LICENSE

%changelog
* Sat Dec 19 2026 Abdullah Hassan <maintainer> - 10.2.0-1
- Processing Intelligence release.

* Sat Dec 19 2026 Abdullah Hassan <maintainer> - 10.1.0-1
- Initial Fedora packaging (prepared; pending first rpmbuild + install test)
