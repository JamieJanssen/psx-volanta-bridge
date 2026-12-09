# PSX Volanta Bridge

**Rust Windows x64 / macOS ARM64 beta: 2.0.0-beta.13**

## Download latest release

- **Windows x64:** [PSX-Volanta-Bridge-Windows-x64.exe](https://github.com/JamieJanssen/psx-volanta-bridge/releases/latest/download/PSX-Volanta-Bridge-Windows-x64.exe)
- **macOS Apple Silicon:** [PSX-Volanta-Bridge-macOS-arm64.zip](https://github.com/JamieJanssen/psx-volanta-bridge/releases/latest/download/PSX-Volanta-Bridge-macOS-arm64.zip)
- [Latest GitHub release (all files)](https://github.com/JamieJanssen/psx-volanta-bridge/releases/latest)

These `latest/download` links follow the latest published GitHub release automatically. Assets must be attached to that release with the exact filenames above.

## Build from source

**Windows x64** (Rust 1.85+):

```powershell
git pull
cargo build --release
```

Output: `target\release\PSX-Volanta-Bridge-Windows-x64.exe`.

**macOS Apple Silicon** (ARM64 Rust and Xcode Command Line Tools):

```bash
git pull
./build_macos.sh
```

Output: `target/macos/PSX Volanta Bridge.app` and `target/macos/PSX-Volanta-Bridge-macOS-arm64.zip`.


A native Windows and macOS companion for Aerowinx PSX and Volanta. This Rust version keeps the **existing Volanta TCP/JSON protocol**, while borrowing the **Windows UI and application behavior** of [PSX Simlink Bridge v2](https://github.com/JamieJanssen/PSX-Simlink-Bridge-v2). It does not use or depend on the SimLink SDK.

The historical Python v1 implementation is retained in [`v1/`](v1/) and is not part of the Rust build.

## Windows details

The app embeds `psx.ico` for the executable, window, and status-badged tray icon. No console is shown on Windows.

## macOS (Apple Silicon)

Requires an Apple Silicon Mac, native ARM64 Rust toolchain, Xcode Command Line Tools and the repository's `psx.icns`. See the **Build from source** commands above.

The app uses native AppKit with a menu-bar status icon, Settings, Debug, About and Quit, including \`--headless\` support. The GUI displays registration, position, MSL/AGL, true heading, GS, engines, squawk and last landing rate. It keeps Volanta's TCP/JSON protocol; **it does not use SimLink**.

macOS saves preferences in UserDefaults, domain \`com.jamiejanssen.psxvolantabridge.v2\`, and the window position through AppKit. There is no macOS INI file. \`Start Volanta automatically\` is disabled by default; enabling it attempts \`open -a Volanta\` when disconnected. The macOS updater uses the release asset \`PSX-Volanta-Bridge-macOS-arm64.zip\` and also checks on headless startup.

The bundle is signed ad-hoc, not Apple-notarized. macOS Gatekeeper may prompt for approval after download. The deployment target is macOS 13.0; older systems and Intel Macs are not supported by this build.

For PSX Launcher, executable:
\`\`\`text
/Applications/PSX Volanta Bridge.app/Contents/MacOS/PSX-Volanta-Bridge-macOS-arm64
\`\`\`
Argument: \`--headless\`.

## Windows UI

- Native dark window: PSX/Volanta connection status, rolling PSX RX and Volanta TX rates
- Flight data: registration, coordinates, MSL/AGL altitude, true heading, GS, engines running, squawk, last landing rate
- Settings / Debug / About / Exit
- Close or minimize to the tray; left-click to restore, right-click for menu
- Green tray badge if both sockets are connected; orange otherwise
- Remember last manually moved window position, including multi-monitor coordinates
- Start minimized or `--headless` (no main window/tray icon; update dialogs can still appear); single-instance behavior

## Settings

The file `PSX-Volanta-Bridge.ini` lives alongside the EXE. Saving Settings creates or updates it. An existing `psx_volanta.ini` can be loaded on first startup.

```ini
[PSX]
host=127.0.0.1
port=10747

[VOLANTA]
host=127.0.0.1
StartAutomatically=false

[Window]
start_minimized=false
x=
y=

[Updater]
CheckForUpdates=true
SkipVersion=
```

Volanta uses fixed TCP port **6746**. PSX defaults to port **10747**.

## Protocol

Retains the Python v1.0 mappings:
- `Qs121` latitude, longitude, true heading, pitch, bank, altitude MSL and derived VS.
- `Qi271` groundspeed; `Qi219` AGL, on-ground threshold (10 ft) and touchdown arming (above 50 ft).
- `Qs481` engines status, `Qs118` transponder, `Qs483` wind.
- `Qs0` registration `AIRCRAFT_UPDATE`; `Qs488` `EVENT_LANDING` touchdown-rate reporting.
- `POSITION_UPDATE` JSON every **0.5 seconds (2 Hz)**. Volanta's simulator identifier stays `msfs` for compatibility.
- **Start Volanta automatically** is optional and disabled by default. When enabled in Settings on Windows, the bridge uses the existing registry-based launcher if Volanta is not connected. Changes take effect immediately after Save. When disabled, the bridge only connects/reconnects and never launches Volanta.
- Reconnects to PSX and Volanta independently.

## Updates

Embeds [PSX-Updater v0.2.0](https://github.com/JamieJanssen/PSX-Updater) as a Rust dependency (no separate executable). Asynchronous GitHub release checks can be disabled completely in Settings. Checks also run in `--headless` mode; when an update is found, the standalone update dialog appears without opening the main window or creating a tray icon. If a compatible release is published with the asset name `PSX-Volanta-Bridge-Windows-x64.exe`, a popup offers **Download / Later / Skip version**. Download opens the URL; it does not install automatically.

## CLI options

`-ip HOST` / `--ip HOST`, `-port PORT` / `--port PORT`, `--volanta-host HOST`, `--headless`, `--debug`, `--help`.

## Beta status

The new macOS port **has not yet been compiled or live-tested on macOS**. The Windows beta.4 was reported working. Test telemetry, landing reports, and Windows GUI/tray behavior before replacing the Python v1.0 bridge.

## macOS connection diagnostics (beta.6)

Enable Debug to inspect every outgoing `POSITION_UPDATE` with latitude/longitude/altitude/GS and incoming TCP responses from Volanta. The bridge now detects a clean close or socket read error from Volanta and reconnects instead of assuming successful socket writes prove the receiver remains connected. This does not change the message payload or Windows implementation.

## Volanta position rate (beta.7)

Windows and macOS now submit the latest PSX position to Volanta every **500 ms (2 Hz)** instead of every 2 seconds (0.5 Hz). The common `SEND_INTERVAL` constant controls both platforms. PSX typically provides about 5 position updates per second; the bridge uses the latest available position rather than sending all intermediate samples. RX should remain near 5 Hz and Volanta TX near 2 Hz when both connections are active. A successful TX indicates a TCP socket write, not proof Volanta has consumed the packet; macOS Debug includes additional telemetry/response diagnostics.

## Cross-platform debug output (beta.8)

When the Debug window is open, both Windows and macOS log each outgoing Volanta `POSITION_UPDATE` with lat/lon/alt/groundspeed, as well as aircraft/landing event types. Windows previously logged connection events only. Verify RX near 5 Hz and TX near 2 Hz; the logged position should change when moving the aircraft. TX represents successful socket writes, not remote acknowledgement.

## Debug log scrolling (beta.9)

Windows and macOS Debug windows automatically follow newly received log lines only while the user is at the bottom. Scrolling up pauses auto-follow and preserves the visible section as new messages arrive. Returning to the bottom resumes following. This affects the log viewer only, not bridge telemetry.

## Volanta precision and Windows Debug copy (beta.10)

Outgoing POSITION_UPDATE latitude and longitude are rounded to six decimal places on Windows and macOS. This reduces unnecessary decimal noise without changing the protocol schema or the 2 Hz transmit interval. Windows Debug now preserves an existing text selection during live refresh and avoids replacing the text while the user is dragging a selection, so Ctrl+C can copy logs. Six-decimal precision is sufficient for moving maps, but excessive coordinate precision has not been established as the cause of Volanta rejecting continuous updates.

## Windows Debug scrolling (beta.11)

Windows Debug no longer replaces the whole text buffer on every timer tick. It appends lines only while the user is at the bottom, and pauses updates when the scrollbar is moved up or text is selected, preserving scroll position and allowing Ctrl+C. Moving back to the bottom resumes updates. Edit control text limit is expanded to support long logs. Flight telemetry and the existing 2 Hz Volanta transmission remain unchanged.

## Windows Debug logging (beta.12)

Reimplemented the Windows Debug viewer to **append only newly received log lines**. During appends, it saves/restores scroll position and text selection without rebuilding the complete control every half-second. Auto-follow occurs only when already at the bottom with no selection. Older log browsing, selecting and Ctrl+C remain available even while telemetry continues. The 400-line model ring-buffer no longer causes repeated full control resets; the display has a high emergency length cap. The Volanta protocol and 2 Hz positions are unchanged.

## Windows Debug pause, copy and resume (beta.13)

Windows Debug now stops refreshing as soon as the log text receives mouse/keyboard focus, leaving scroll position and text selection untouched. **Copy Log** copies the entire currently shown log to the clipboard. **Resume** resumes live updates and automatically follows the bottom. The bridge telemetry worker keeps running at the existing 2 Hz regardless of the Debug display state. This intentionally replaces the previous fragile automatic scroll-resume behavior with an explicit button.

## macOS menu bar Show/Hide (beta.13)

The macOS status menu uses explicit main-window visibility state rather than relying on AppKit's `visible` flag. Show activates and foregrounds the existing window; Hide orders it out, including when the window's close or minimize controls are used. The menu label switches between Show Window and Hide Window. Headless behavior and Volanta telemetry are unchanged.
