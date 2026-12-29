# map

- `desktop/cargo/` in `yrmuq/.github` handles packaging, upgrade checks and profile isolation. The project selects it with `desktop.package_layout` in `.github/project.yml`.
- `third_party/iced_tiny_skia/` clips cached text at dropdown edges and rotates cached SVGs around their centers.

- `src/main.rs`, `src/app.rs` and `src/ui.rs` start the iced daemon, handle messages and render the panel, settings and button editor.
- `src/layer.rs` runs the Wayland tray layer via iced_exwlshell. `src/shell.rs`, `src/viewport.rs` and `src/motion.rs` compute output placement, input geometry and transitions. `third_party/` contains the iced_winit and softbuffer patches.
- `src/tray.rs` receives ksni activation coordinates and tokens. `src/icons.rs` resolves the host theme and bundled Breeze graphics from `ui/icons/`. `src/assets/` contains the application and tray icons.
- `src/theme.rs` and `src/theme/portal.rs` follow KDE colors, fonts and the Settings portal. `src/i18n.rs` loads `languages/*.ini`.
- `src/config.rs` handles migration, private JSON settings, autostart and button ordering. `src/channel.rs` supplies per-channel names, IDs and storage directories. `src/main.rs` forwards window requests to the running instance.
- `src/connection.rs` routes client events and manages connection settings and refresh animation timing. `src/client.rs` uses reqwest and tokio-tungstenite for registration, subscriptions, connection checks, reconnects and actions. `src/ha.rs` maps Home Assistant entities, service calls and push payloads.
- `src/notices.rs` stores history and attachments. `src/notify.rs` retrieves pictures and sends desktop notifications with zbus.
- `src/about.rs` reads attribution and approved component links from `src/components.md` and counts Dev gestures. The attribution test checks the README table against this resource. `src/updates.rs` compares the stable base with GitHub Latest and opens links through the desktop portal.
- `.github/project.yml`, workflow callers and `renovate.json` select the shared desktop profile, numbered drafts, dependency policy and distribution workflows.
- `packaging/check.sh` runs local checks. `packaging/appimage/` and `packaging/flatpak/` build the desktop packages. `packaging/tests/` verifies native sessions, Plasma, live theme changes and Gear Lever updates.
- `packaging/flatpak/io.github.yrmuq.yoin.metainfo.xml` — Flatpak release history updated by the shared version writer. `packaging/flatpak/release.asc` is a historical key only. The current signing key is identified by the digest in `.github/project.yml`.
- `assets/screenshot-dark.webp` and `assets/screenshot-light.webp` — matching settings screenshots for the README.
- `packaging/tests/profile.json` — synthetic upgrade fixture for shared package checks.
