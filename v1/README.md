# PSX Volanta Bridge v1 (Python archive)

This directory contains the original **Python v1.0** implementation, kept only as a historical reference after the Rust v2 rewrite.

## Contents

- `psx_volanta.py` — original Python TCP/JSON bridge for Aerowinx PSX and Volanta.
- `psx_volanta.ini` — original default connection settings.
- `requirements.txt` — Python packaging/build dependencies.

## Run legacy version

```powershell
cd v1
python psx_volanta.py
```

The Python version sends Volanta position telemetry every two seconds, aircraft registration changes, and landing events. It may start the Volanta desktop app automatically on Windows.

The actively maintained Rust application is in the repository root. This archive can be deleted without affecting the Rust build. Git history continues to preserve it.
