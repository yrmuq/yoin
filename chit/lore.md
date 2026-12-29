## Protected Areas

- Keep the native Plasma tray on `ksni` with `iced` and `iced_exwlshell` windows. Avoid Qt and browser engines so the app remains a standalone AppImage and Flatpak.

## Required Behavior

- Only stable packages enable the `stable` feature. Keep local builds isolated so they never read or replace a stable profile.

- Compare development builds against their stable base so the same stable version never appears as an update.

- Default to tray animations and manual update checks. Preserve explicitly saved values.

- Turning off notifications clears local history and both attachment directories and hides the triangle. Preserve the configured history limit for reactivation.
- Start with KDE defaults to enabled. Respect a saved opt-out across upgrades and appearance resets.

- In Settings, reserve the accent border for the selected tab. Use neutral borders for other controls, including hovered and focused inputs.
- Keep the Home Assistant button at the top left of the tray panel. Show connection status on hover and open Settings if no address is set. Use fills, never accent borders, for active tray controls.
- On compatible Plasma Wayland, only Settings may create a taskbar window. A native fallback window is acceptable on X11 and Wayland without layer-shell. Leave user KWin rules untouched.
- A Home Assistant notification is missed when Yoin is stopped because mobile_app uses a live local push channel. Keep the connection alive when all windows are closed.
- Request the token again when the origin changes so a hidden token is never silently sent to a different server.
- Block ambiguous lock and alarm actions to avoid acting on a stale or unsafe state.
- Subscribe before requesting the initial device list so changes during startup cannot be missed.
- Leave the history and its storage limit untouched on appearance reset to avoid data loss.
- Keep unreadable history read-only until recovery or explicit deletion. Remove pictures only once the shortened history is saved.
- Respect KDE autostart opt-outs and keep each package in control of its own entry.
- Probe the saved Home Assistant session when Settings opens or the circular arrow is pressed. Only Save & Connect may apply unsaved edits.
- Keep the connection banner stationary during manual checks. Show one clockwise turn over one second even for fast replies, and wait for an actual response before reporting success.
- Do not replay actions after a reconnect. Only dispatch presses from the current ready session.
- Keep the Dev tab hidden until five logo clicks within two seconds. A second sequence hides it. Revealing it does not select it.
- Reserve all tile columns and a fixed layer height. Changing notification count must leave the panel anchored and unused space click-through.
- Treat the history limit as a storage limit. At zero, enabled desktop notifications continue without saving a history entry.
- Keep entity, label and icon aligned through edits, drag and drop, and migration. Saved credentials and webhook registration must survive upgrades.

## Compatibility Workarounds

- Only the legacy tile offset key treats −6 px as the old default. The current key must preserve a manual −6 px selection after restart.

- Keep dropdowns shadow-free until the software renderer clips shadows to the redraw area. Repainting a hovered row otherwise darkens neighboring rows.

- Keep the iced_tiny_skia patch until cached text uses measured glyph bounds for clipping. Otherwise partially visible options overlap the menu button.

- Prefer portal color changes in Flatpak because a replaced kdeglobals file can stay stale. Keep the file fallback until all supported desktops expose a preference.
- Keep the softbuffer ARGB8888 and iced_winit synchronous resize patches until upstream preserves transparency and updates Wayland viewports on resize.
- Keep the SVG rotation patch until upstream tiny-skia rotates the cached raster around its center. Using the rotation matrix diagonal as the scale shrinks and displaces the arrow.
- Rotate the switch in its SVG viewBox to keep its corners within the icon bounds.

## External Compatibility Constraints

- Keep the Flatpak app ID and remote name stable. Earlier installations need the new signing key imported once and the remote URL changed to the Pages root to keep receiving updates.
- Keep host Wayland, Mesa and Fontconfig libraries outside the AppImage to avoid driver and configuration conflicts.
