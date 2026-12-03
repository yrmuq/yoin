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
- `src/place.rs`, `kwin/placer.js` — safe KWin rule updates with backups and `Order`/legacy `rules` support, plus tray placement.
- `src/theme.rs` — the KDE color scheme and the font.
- `src/icons.rs`, `ui/icons/` — bundled Breeze choices for Home Assistant buttons and system-theme header icons; only the sideways switch is rasterized.
- `src/i18n.rs` — `languages/*.ini`. A line is `id = English original = text shown`.
- `ui/app.slint` — tray windows and settings, button tabs, draggable cards, the child button editor, About, and Dev size controls.
- `languages/` — `English.ini` and `Russian.ini`.

## Packaging
- `packaging/appimage/build.sh` — builds the x86_64 AppImage and checksum, selects stable or prerelease update metadata and pins `appimagetool`.
- `packaging/release/appimage-index.py`, `.github/workflows/appimage-updates.yml` — generate the Gear Lever prerelease update index from published AppImage pairs and deploy it to GitHub Pages.
- `.github/workflows/appimage.yml` — manual image build. It does not publish a release.
- `.github/workflows/release.yml` — a merge commit from `dev` into `main` raises Y, publishes `X.Y.0`, and merges that version back into `dev`.
- `.github/workflows/dev.yml` — every push to `dev` updates the draft. It does not take a version number or create a tag.
- `.github/workflows/deps.yml`, `.github/workflows/dependency-build.yml` — route Dependabot PRs, then test and scan the exact candidate before merging into `deps`.
- `.github/workflows/weekly-prerelease.yml`, `packaging/release/weekly-plan.py` — reserve the Friday cutoff SHA and version, then test, build and publish the weekly AppImage from that source.
- `.github/workflows/pins.yml` — appimagetool pin PRs into `deps`, Friday 09:00 UTC.
- `.github/workflows/trivy.yml` — read-only Trivy scans for PRs, exact dependency candidates and the fresh dev release gate.
- `.github/workflows/trivy-scheduled.yml` — Friday 09:00 UTC Trivy scan of `deps`, fix proposals and expired or obsolete waiver cleanup PRs.
- `packaging/security/`, `.trivyignore.yaml` — evidence for both Cargo lockfiles and temporary waivers scoped to an advisory and exact lockfile paths.
- `.github/workflows/sync-deps.yml` — on a push to `main`, updates `deps` from `main` and keeps commits that exist only on `deps`.
- `packaging/release/` — versioning, draft and release publication, Dependabot routing, and dependency branch synchronization.
- `packaging/appimage/check-session.sh` — opens the AppImage with a fresh profile in native X11 and Wayland and checks its D-Bus tray item.
- `packaging/flatpak/build-test.sh` — builds the optional x86_64 Flatpak development bundle.

## Libraries
- `slint` — the windows. FemtoVG draws them.
- `ksni` — the tray icon.
- `tokio-tungstenite` — the Home Assistant websocket.
- `zbus` — notifications and the KWin rule.
- `resvg` — icon rasterizing.

## Do not open
- `packaging/appimage/build/` — local build output.
- `target/` — compiler output.
