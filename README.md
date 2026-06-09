# PSX Volanta Bridge

A lightweight Python bridge that streams aircraft position data from **Aerowinx PSX** to **Volanta** over local TCP sockets.

## What it does

* Connects to PSX and subscribes to the required simulator variables.
* Connects to Volanta's local bridge endpoint.
* Automatically starts Volanta if it is installed but not already running.
* Automatically reconnects to PSX after a disconnect or simulator restart.
* Automatically reconnects to Volanta if the local bridge connection is lost.
* Parses PSX state updates (position, heading, altitude, groundspeed, squawk, pitch, bank).
* Calculates vertical speed from altitude changes over time.
* Synchronizes aircraft registration with Volanta.
* Reports landing events including touchdown rate and wind data.
* Sends periodic `POSITION_UPDATE` stream messages to Volanta.
* Provides a minimal console interface showing only connection status.

## Requirements

* Python 3.10+ (recommended)
* Aerowinx PSX with TCP server enabled
* Volanta desktop application

Python dependencies are listed in `requirements.txt`.

## Installation

```bash
python -m venv .venv
source .venv/bin/activate
pip install -r requirements.txt
```

## Usage

1. Start PSX.
2. Run the bridge:

```bash
python psx_volanta.py
```

Volanta will be started automatically if it is installed and not already running.

The bridge will continue retrying until both PSX and Volanta become available.

## Configuration

Configuration is stored in `psx_volanta.ini`.

```ini
[PSX]
host = 127.0.0.1
port = 10747

[VOLANTA]
host = 127.0.0.1
```

The INI file is automatically created with default values if it does not exist.

### Notes

* Volanta uses a fixed local TCP port (`6746`) and therefore does not require configuration.
* The bridge identifies the simulator as `msfs` in outgoing payloads because Volanta expects a simulator identifier.
* Aircraft registration changes are automatically synchronized with Volanta.
* Landing events are sent using PSX touchdown data.
* On shutdown (`Ctrl+C`), the bridge attempts to close both connections cleanly.

## Console Output

```text
===============================================================
               PSX ↔ Volanta Bridge v1.0
---------------------------------------------------------------
                 Jamie Janssen © 2026
===============================================================

[PSX] Connected
[Volanta] Connected
```

If either connection is lost, the bridge will automatically retry:

```text
[PSX] Retry connection...
```

or

```text
[Volanta] Retry connection...
```
