# Error codes

| Code | Meaning / Cause |
| --- | --- |
| `YOIN-HISTORY` | Could not remove saved notifications or cached attachments. |
| `YOIN-E001` | The graphics backend could not initialize. |
| `YOIN-E002` | The async runtime could not start. |
| `YOIN-E003` | The StatusNotifier tray item could not be exported on D-Bus. |
| `YOIN-E019` | Address and token are required. |
| `YOIN-E020` | Could not write autostart: the reported detail. |
| `YOIN-E024` | Disconnected. |
| `YOIN-E027` | Home Assistant rejected the token. |
| `YOIN-E028` | Could not reach Home Assistant. |
| `YOIN-E030` | Registration returned junk. |
| `YOIN-E031` | Home Assistant did not return a webhook id. |
| `YOIN-E110` | The Home Assistant address is not a valid HTTP or HTTPS URL. |
| `YOIN-E111` | The WebSocket connection timed out. |
| `YOIN-E112` | Home Assistant did not confirm the subscriptions in time. |
| `YOIN-E113` | The WebSocket connection stopped responding. |
| `YOIN-E114` | Could not initialize the registration client. |
| `YOIN-E115` | The registration request timed out. |
| `YOIN-E116` | Could not send the registration request to Home Assistant. |
| `YOIN-E117` | Home Assistant rejected registration with HTTP status the reported detail. |
| `YOIN-E118` | Home Assistant rejected the registration request. |
| `YOIN-E119` | Home Assistant could not run the action: the reported detail. |
| `YOIN-E125` | The settings file could not be written. |
| `YOIN-CONFIG-READ` | Settings could not be read or decoded. The original file is preserved. |
| `YOIN-ARGUMENT` | Unknown command-line argument. |
| `YOIN-INSTANCE` | Could not create or lock the instance file. |
| `YOIN-LAYER` | The Wayland tray renderer stopped. A regular window is used instead. |
| `YOIN-LINK` | The desktop portal failed to open a link. |
| `YOIN-UPDATE-REQUEST` | The HTTP client could not contact GitHub. |
| `YOIN-UPDATE-HTTP` | GitHub returned an unsuccessful HTTP status. |
| `YOIN-UPDATE-BODY` | The GitHub release response was interrupted. |
| `YOIN-UPDATE-DECODE` | The release JSON was invalid. |
| `YOIN-UPDATE-CHANNEL` | GitHub returned a draft or prerelease. |
| `YOIN-UPDATE-RELEASE-VERSION` | The release tag is invalid. |
| `YOIN-UPDATE-INSTALLED-VERSION` | The installed version is invalid. |
| `YOIN-E188` | The server address changed. The previous token cannot be sent without re-entry. |
| `YOIN-E189` | Home Assistant rejected the push channel subscription. |
| `YOIN-E190` | Home Assistant rejected the initial device state request. |
| `YOIN-E191` | Home Assistant rejected the state change subscription. |
| `YOIN-E192` | There is no supported action for the entity and its current state. |
| `YOIN-E193` | Home Assistant rejected the service call without a specific message. |
| `YOIN-E194` | The outgoing connection to Home Assistant failed. |
| `YOIN-E195` | The action result is unknown because no reply arrived within 15 seconds. |
| `YOIN-E196` | The connection closed while waiting for an action result. |
| `YOIN-E197` | The desktop notification service was unavailable or rejected the notification. |
| `YOIN-E198` | The system image opener could not start or returned a failure. |
| `YOIN-E199` | The notification history could not be loaded safely. Recording is suspended to preserve the original. |
| `YOIN-E200` | The history file could not be written or replaced. Existing attachments are preserved. |
| `YOIN-E201` | The temporary attachment could not be copied to private history. |
| `YOIN-E202` | The running application did not accept the requested window command. |
| `YOIN-E203` | The client already has 64 pending actions and did not send another one. |
| `YOIN-E204` | The initial state response did not contain a list. |
| `YOIN-E205` | Stored notification history contains invalid data. |
| `YOIN-E206` | The running application could not open its local command socket. |

## Deprecated

| Code | Meaning / Cause |
| --- | --- |
| `YOIN-E004` | The native window handle was unavailable immediately after creation. |
| `YOIN-E005` | The native window handle was unavailable after showing the window. |
| `YOIN-E006` | The native window could not be shown. |
| `YOIN-E007` | The AppImage did not expose a library directory for inspection. |
| `YOIN-E008` | The AppImage contains a library reserved for the host system. |
| `YOIN-E009` | Fontconfig reported a warning or error while reading the host configuration in a native smoke test. |
| `YOIN-E023` | KWin did not place the button window. |
| `YOIN-E029` | Registration failed (the reported detail). |
| `YOIN-E120` | The HTTP client for checking updates could not initialize. |
| `YOIN-E121` | The update request to GitHub failed before receiving a response. |
| `YOIN-E122` | GitHub returned an unsuccessful HTTP status for the update request. |
| `YOIN-E123` | The GitHub release response body could not be read. |
| `YOIN-E124` | The GitHub release list or local application version had an invalid format. |
| `YOIN-E061` | Deprecated. General update-check failure. |
| `YOIN-E032` | Connection failed. |
| `YOIN-E033` | The action failed. |
