# PSX Volanta Bridge

A lightweight Python bridge that streams aircraft position data from **Aerowinx PSX** to **Volanta** over local TCP sockets.

## What it does

- Connects to PSX (`127.0.0.1:10747`) and subscribes to key datarefs.
- Connects to Volanta's local bridge endpoint (`127.0.0.1:6746`).
- Parses PSX state updates (position, heading, altitude, groundspeed, squawk, pitch, bank).
- Calculates vertical speed from altitude deltas over time.
- Sends periodic `POSITION_UPDATE` stream messages to Volanta (every 5 seconds).
- Prints a live terminal status display.

## Requirements

- Python 3.10+ (recommended)
- Running PSX instance with TCP server available on `127.0.0.1:10747`
- Running Volanta desktop app exposing local endpoint on `127.0.0.1:6746`

Python dependencies are listed in `requirements.txt`.

## Installation

```bash
python -m venv .venv
source .venv/bin/activate
pip install -r requirements.txt
```

## Usage

1. Start PSX.
2. Start Volanta.
3. Run the bridge:

```bash
python psx_volanta.py
```

The script retries connections until both endpoints are available.

## Configuration

Connection targets and update timing are constants at the top of `psx_volanta.py`:

- `VOLANTA_HOST`, `VOLANTA_PORT`
- `PSX_HOST`, `PSX_PORT`
- `SEND_INTERVAL`
- `PRINT_INTERVAL`

Adjust as needed for your setup.

## Notes

- The bridge currently identifies the sim as `msfs` in outgoing payloads because Volanta expects a sim identifier.
- On shutdown (`Ctrl+C`), the script attempts to send `exit` to PSX and then closes both sockets cleanly.
