# map

Read only the row the task needs.

## Own code
- `src/main.rs` — starts the tray, the button window, notices, and settings.
- `src/windows.rs` — sets initial panel attributes, serializes component construction and native window creation, preserves each taskbar class, and runs panel setup after the native window has rendered its first frame.
- `src/tray.rs` — the StatusNotifier icon. Left click toggles the window.
- `src/client.rs` — the Home Assistant websocket: register, call a service, follow state.
- `src/ha.rs` — service URLs and which domains toggle.
- `src/config.rs` — configuration, aligned button labels/icons, drag ordering, and locked or remembered settings dimensions.
- `src/notices.rs` — the newest notices. The count is a setting, from 0 to 11.
- `src/notify.rs` — a desktop notification on the session bus.
- `src/place.rs`, `kwin/placer.js` — tray placement through KWin scripting, plus safe native KWin rule updates with backups and `Order`/legacy `rules` support.
- `src/theme.rs` — the KDE color scheme and the font.
- `src/icons.rs`, `ui/icons/` — bundled Breeze choices for Home Assistant buttons and header icons from the host theme, including Flatpak exports; only the sideways switch is rasterized.
- `src/i18n.rs` — `languages/*.ini`. A line is `id = English original = text shown`.
- `ui/app.slint` — tray windows and settings, button tabs, draggable cards, the child button editor, About, and Dev size controls.
- `languages/` — `English.ini` and `Russian.ini`.

## Packaging
- `packaging/appimage/build.sh`, `packaging/appimage/host-libraries.sh` — build the x86_64 AppImage with host-coupled library exclusions, stable update metadata and a pinned `appimagetool`.
- `.github/workflows/appimage.yml` — manual image build. It does not publish a release.
- `.github/workflows/release.yml` — a merge commit from `dev` into `main` raises Y, publishes `X.Y.0`, and merges that version back into `dev`. A failed release can be retried on `main` by supplying its merge SHA. The retry requires matching program files and version.
- `.github/workflows/dev.yml` — builds and verifies the dev AppImage and the manually requested Flatpak bundle, then verifies release asset digests.
- `.github/workflows/dependency-route.yml`, `.github/workflows/dependency-build.yml` — classify Dependabot updates, then test and scan the exact eligible candidate before merging into `main`.
- `.github/workflows/weekly-stable.yml`, `.github/scripts/weekly-plan.py` — allocate a stable patch from the exact Friday cutoff on `main` when program files have changed since the latest stable release.
- `.github/workflows/build-stable.yml`, `.github/workflows/publish-stable.yml` — build and verify both formats from one versioned tree, deploy the signed stable Flatpak repository, then publish the AppImage, Flatpak bundle, Flatpak reference and combined checksums.
- `.github/workflows/pins.yml` — verify runner, smoke-test, Flatpak and appimagetool pins and propose updates to `main`.
- `.github/workflows/trivy.yml` — read-only Trivy scans for PRs, exact dependency candidates and the fresh dev release gate.
- `.github/workflows/trivy-scheduled.yml` — Friday 09:00 UTC Trivy scan of `main`, fix proposals and expired or obsolete waiver cleanup PRs.
- `packaging/security/`, `.trivyignore.yaml` — complete findings for both Cargo lockfiles, SARIF and Trivy-native filtering for the pre-release gate.
- `.github/workflows/sync-dev.yml` — integrates the current `main` into `dev` and stops on a conflict.
- `packaging/release/` — version files, dependency candidate verification, and draft and stable publication.
- `packaging/appimage/check-session.sh`, `.github/workflows/check-appimage.yml` — verify AppImage contents and open the package with a fresh profile in native X11 and Wayland on Ubuntu and Fedora.
- `packaging/flatpak/build.sh` — builds the x86_64 Flatpak bundle from the prepared release tree or the committed development source.
- `packaging/flatpak/repository.sh`, `packaging/flatpak/verify-release.sh` — prepare the signed stable repository and verify installation and in-place updates.

## Libraries
- `slint` — the windows. FemtoVG draws them.
- `ksni` — the tray icon.
- `tokio-tungstenite` — the Home Assistant websocket.
- `zbus` — notifications and the KWin rule.
- `resvg` — icon rasterizing.

## Do not open
- `packaging/appimage/build/` — local build output.
- `target/` — compiler output.
