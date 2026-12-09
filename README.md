# PSX Volanta Bridge

**Rust Windows beta: 2.0.0-beta.4**

A native Windows companion for Aerowinx PSX and Volanta. This Rust version keeps the **existing Volanta TCP/JSON protocol**, while borrowing the **Windows UI and application behavior** of [PSX Simlink Bridge v2](https://github.com/JamieJanssen/PSX-Simlink-Bridge-v2). It does not use or depend on the SimLink SDK.

The historical Python v1 implementation is retained in [`v1/`](v1/) and is not part of the Rust build.

## Build

Rust 1.85+ with a Windows x64 toolchain:

```powershell
cargo build --release
```

Output: `target\release\PSX-Volanta-Bridge-Windows-x64.exe`.

The app embeds `psx.ico` for the executable, window, and status-badged tray icon. No console is shown on Windows.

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
- `POSITION_UPDATE` JSON every **2 seconds**. Volanta's simulator identifier stays `msfs` for compatibility.
- **Start Volanta automatically** is optional and disabled by default. When enabled in Settings, the bridge uses the existing Windows registry-based launcher if Volanta is not connected. Changes take effect immediately after Save. When disabled, the bridge only connects/reconnects and never launches Volanta.
- Reconnects to PSX and Volanta independently.

## Updates

Embeds [PSX-Updater v0.2.0](https://github.com/JamieJanssen/PSX-Updater) as a Rust dependency (no separate executable). Asynchronous GitHub release checks can be disabled completely in Settings. Checks also run in `--headless` mode; when an update is found, the standalone update dialog appears without opening the main window or creating a tray icon. If a compatible release is published with the asset name `PSX-Volanta-Bridge-Windows-x64.exe`, a popup offers **Download / Later / Skip version**. Download opens the URL; it does not install automatically.

## CLI options

`-ip HOST` / `--ip HOST`, `-port PORT` / `--port PORT`, `--volanta-host HOST`, `--headless`, `--debug`, `--help`.

## Beta status

The Rust rewrite has been committed but **has not been compiled or live-tested against PSX/Volanta yet**. Test telemetry, landing reports, and Windows GUI/tray behavior before replacing the Python v1.0 bridge.
