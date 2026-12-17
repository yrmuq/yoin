<div align="center">

  <img src="assets/logo.webp" alt="yoin" width="96">

  <h1>yoin</h1>

  [![License: GPL v3+](https://img.shields.io/badge/License-GPLv3%2B-blue.svg)](https://www.gnu.org/licenses/gpl-3.0)
  [![Latest Release](https://img.shields.io/github/v/release/yrmuq/yoin)](https://github.com/yrmuq/yoin/releases/latest)

</div>

---

> [!NOTE]
> `yoin` is in active development. Behavior can change, bugs may occur, and saved settings may become outdated. Use **Reset** in General to restore the default settings.

---

> [!WARNING]
> Yoin is an independent project. It uses Home Assistant's local API and adapts the tray and window code from [Shinpi](https://github.com/yrmuq/shinpi). It has no affiliation with the Open Home Foundation.

---

Yoin puts Home Assistant controls and local push notifications in the KDE Plasma tray. The Rust client keeps its WebSocket connection open while the native `iced` windows are closed.

<p align="center"><img src="assets/screenshot.webp" alt="screenshot" width="59%"></p>

---

## Features

- Up to ten tray buttons for Home Assistant entities that toggle between two states, plus scripts.
- Notifications through the device's `notify.mobile_app_<name>` service. If `yoin` is not running, the notification is missed. There is no cloud push.
- Optional start with the Plasma session.
- Settings, the token, and the button list stay in `~/.config/yoin/config.json` for AppImage and `~/.var/app/io.github.yrmuq.yoin/config/yoin/config.json` for Flatpak. Both use file mode `0600`.

---

<details>
<summary><h2>Controls & Shortcuts</h2></summary>

| Input | Action |
| :--- | :--- |
| Connection | Enter your server URL, a long-lived access token and a device name. Save & Connect appears for incomplete or changed settings and keeps the window open. |
| Circular arrow in Connection | Check the saved connection without applying edits. Opening Settings also checks the connection. |
| Left click (tray) | Open or close the button window. |
| House (top left) | Open Home Assistant in the browser. Without a configured address, open Settings. |
| Right click (tray) | Settings and Quit. |
| Eye beside the token | Show or hide the saved long-lived access token. |
| Button | Run the bound entity. The window stays open. An empty button opens Settings. |
| General | Choose the language, theme, list or square tiles, scale, 3–6 columns, position, animation and history limit. |
| Start with KDE in General | Launch at login. Enabled by default. |
| Enable notifications in General → Notifications | Switch off to stop desktop notifications, hide the triangle and erase local history including saved and cached pictures. |
| Pin | Keep the panel open when another window takes focus. |
| Arrow | Expand or collapse recent notifications. Set their count to zero to disable history. |
| Notification picture | Open the saved image. |
| Pencil (Devices) | Choose the Home Assistant entity, tray label, and Breeze icon. Save applies changes. Click the top-right `×` or outside the editor to discard changes. |
| Left-button drag (Devices) | Reorder the cards and their corresponding tray buttons. |
| Button icon size (Dev) | Scale the entity icons in the tray. The default is 140%. |
| Tile content vertical offset (Dev) | Move the tile icon and label together. Negative values move them up, positive values move them down. The default is −2 px. |

Tray panel animations are enabled by default. Update checks are manual unless you enable “Automatically check for updates” in Dev.

Controls are disabled until Home Assistant confirms all subscriptions. Clicks during an outage are discarded. On Plasma Wayland with layer-shell, the panel opens next to the tray without a taskbar entry. X11 and other Wayland compositors may show an entry. You can remove old Yoin window rules in KDE System Settings.

A notification uses the device name from Settings. `Fedora` is `notify.mobile_app_fedora`.

</details>

---

## Installation & Usage

### Architecture & Format Support

| Format | `x86_64` | `arm64` |
| --- | :---: | :---: |
| `AppImage` | ✅ | ❌ |
| `Flatpak` | ✅ | ❌ |

| Format | Native Wayland | Native X11 |
| --- | :---: | :---: |
| `AppImage` | ✅ | ✅ |
| `Flatpak` | ✅ | ✅ |

### Release Scheme

Breaking changes raise the major version. New features raise the minor version. Fixes and eligible weekly dependency or security updates raise the patch version. Each stable release provides a combined `SHA256SUMS` manifest.

Download the [latest stable release](https://github.com/yrmuq/yoin/releases/latest) or browse [all releases](https://github.com/yrmuq/yoin/releases). Development builds are kept in a private draft.

### AppImage

Requires `x86_64` Linux, working graphics drivers, a system D-Bus and a StatusNotifier-compatible tray. CI tests on Ubuntu 26.04 and Fedora 45. KDE Plasma is the primary desktop environment.

Get the AppImage from the [latest stable release](https://github.com/yrmuq/yoin/releases/latest) or find an earlier build in the [release archive](https://github.com/yrmuq/yoin/releases).

Import only `Yoin-x86_64.AppImage` into [Gear Lever](https://flathub.org/apps/it.mijorus.gearlever) to install and integrate it with the desktop. The AppImage embeds a GitHub Releases URL that Gear Lever can use to find the stable `.zsync` file for delta updates.

### Flatpak

Install the `x86_64` stable branch with `Yoin.flatpakref` from the stable release. It uses the signed repository at [yrmuq.github.io/yoin](https://yrmuq.github.io/yoin/). `arm64` packages are not built. Test bundles use a separate branch.

Packages are distributed through GitHub Releases. `yoin` is not listed on Flathub. Open `Yoin.flatpakref` in your software manager to install it. Subsequent updates use `flatpak update` or a compatible desktop software manager. [Warehouse](https://flathub.org/apps/io.github.flattool.Warehouse) can manage installed Flatpak applications. The standalone `.flatpak` bundle is an additional installation option. Prefer `.flatpakref` to configure the signed update remote.

For existing user installations from 0.21.0 or earlier, import the new signing key once to keep your settings and resume updates. This also sets the current repository address. For a system installation, replace `--user` with `--system`.

```sh
(
  set -e
  key=$(mktemp)
  trap 'rm -f -- "$key"' EXIT
  curl -fsSL https://yrmuq.github.io/yoin/yoin.gpg -o "$key"
  echo "3bfbccf12af327f39d352bd8e7907fab653ecb02f6266fcdd214545683e5d0ae  $key" | sha256sum -c -
  flatpak remote-modify --user --url=https://yrmuq.github.io/yoin/ --gpg-import="$key" yoin
  flatpak update --user io.github.yrmuq.yoin
)
```

---

## License & Attribution

`yoin` is licensed under [GPL-3.0-or-later](LICENSE). See the [application error reference](docs/errors.md) for diagnostic codes. See [NOTICE](NOTICE), the [Breeze icon license](ui/icons/COPYING) and [bundled component notices](packaging/appimage/BUNDLED.txt) for attribution details.

| Component | Upstream | License | Integration Details |
| --- | --- | --- | --- |
| Breeze icons | [KDE/breeze-icons](https://github.com/KDE/breeze-icons) | `LGPL-3.0-or-later` | Bundled SVG icons for buttons and controls. |
| Shinpi | [yrmuq/shinpi](https://github.com/yrmuq/shinpi) | `GPL-3.0-or-later` | Tray layout, themes and window lifecycle. |
| `iced` | [iced-rs/iced](https://github.com/iced-rs/iced) | `MIT` | Interface and window management. |
| `iced_tiny_skia` | [iced-rs/iced](https://github.com/iced-rs/iced) | `MIT` | Text clipping in scrollable menus. |
| `iced_winit` | [iced-rs/iced](https://github.com/iced-rs/iced) | `MIT` | Synchronous window resizing on Wayland. |
| `iced_exwlshell` | [waycrate/exwlshelleventloop](https://github.com/waycrate/exwlshelleventloop) | `MIT` | Wayland tray panel. |
| `tiny-skia` | [RazrFalcon/tiny-skia](https://github.com/RazrFalcon/tiny-skia) | `BSD-3-Clause` | Software rendering. |
| `softbuffer` | [rust-windowing/softbuffer](https://github.com/rust-windowing/softbuffer) | `MIT OR Apache-2.0` | Wayland buffers with transparency. |
| `ksni` | [iovxw/ksni](https://github.com/iovxw/ksni) | `Unlicense` | StatusNotifier tray integration. |
| `zbus` | [z-galaxy/zbus](https://github.com/z-galaxy/zbus) | `MIT` | Desktop notifications and portals. |
| `tokio` | [tokio-rs/tokio](https://github.com/tokio-rs/tokio) | `MIT` | Background tasks. |
| `tokio-tungstenite` | [snapview/tokio-tungstenite](https://github.com/snapview/tokio-tungstenite) | `MIT` | Home Assistant WebSocket connection. |
| `reqwest` | [seanmonstar/reqwest](https://github.com/seanmonstar/reqwest) | `MIT OR Apache-2.0` | Device registration, attachments and update checks. |
