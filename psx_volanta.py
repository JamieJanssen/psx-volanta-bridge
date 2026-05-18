import socket
import json
import time
import math
import select
import os

VOLANTA_HOST = "127.0.0.1"
VOLANTA_PORT = 6746

PSX_HOST = "127.0.0.1"
PSX_PORT = 10747

VERSION = "0.6"

SEND_INTERVAL = 5.0
PRINT_INTERVAL = 1


def print_header():
    print(f"""
===============================================================
               PSX ↔ Volanta Bridge v{VERSION}
---------------------------------------------------------------
                 Jamie Janssen © 2026
===============================================================
""")


os.system("cls" if os.name == "nt" else "clear")
print_header()
print("Initializing network connections...\n")


def send_json(sock, payload):
    msg = json.dumps(payload, separators=(",", ":")) + "\n"
    sock.sendall(msg.encode("utf-8"))


def connect_with_retry(host, port, name):
    while True:
        try:
            print(f"Connecting to {name} on {host}:{port}...")

            sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            sock.connect((host, port))

            print(f"Connected to {name}")
            return sock

        except (ConnectionRefusedError, OSError) as e:
            print(f"{name} not available: {e}")
            print("Retrying in 5 seconds...\n")

            try:
                sock.close()
            except Exception:
                pass

            time.sleep(5)


def print_status(volanta_status, psx_data):
    os.system("cls" if os.name == "nt" else "clear")

    print_header()

    print(volanta_status)

    print(
        f"LAT {psx_data['latitude']:.6f}  "
        f"LON {psx_data['longitude']:.6f}  "
        f"HDG {psx_data['headingTrue']:.1f}  "
        f"ALT {psx_data['altitudeAmsl']:.0f} ft"
    )

    print(
        f"AGL {psx_data['altitudeAgl']:.0f} ft  "
        f"GS {psx_data['groundSpeed']} kt  "
        f"VS {psx_data['verticalSpeed']:+.0f} fpm  "
        f"SQWK {psx_data['squawk']}",
        flush=True
    )


def parse_qs121(line, groundspeed, altitude_agl_ft, vertical_speed, squawk, on_ground):
    if not line.startswith("Qs121="):
        return None

    values = line.strip().split("=", 1)[1].split(";")

    if len(values) < 7:
        return None

    pitch_deg = math.degrees(int(values[0]) / 1000.0)
    bank_deg = math.degrees(int(values[1]) / 1000.0)
    heading_deg = math.degrees(float(values[2])) % 360.0

    altitude_ft = int(values[3]) / 1000.0

    latitude_deg = math.degrees(float(values[5]))
    longitude_deg = math.degrees(float(values[6]))

    return {
        "latitude": latitude_deg,
        "longitude": longitude_deg,
        "altitudeAmsl": altitude_ft,
        "altitudeAgl": max(0, altitude_agl_ft),
        "headingTrue": heading_deg,
        "groundSpeed": groundspeed,
        "verticalSpeed": vertical_speed,
        "squawk": squawk,
        "pitch": pitch_deg,
        "bank": bank_deg,
        "onGround": on_ground
    }


def build_volanta_position(psx_data):
    return {
        "data": {
            "latitude": psx_data["latitude"],
            "longitude": psx_data["longitude"],
            "altitudeAmsl": psx_data["altitudeAmsl"],
            "altitudeAgl": psx_data["altitudeAgl"],
            "headingTrue": psx_data["headingTrue"],
            "groundSpeed": psx_data["groundSpeed"],
            "verticalSpeed": psx_data["verticalSpeed"],
            "transponder": psx_data["squawk"],
            "pitch": psx_data["pitch"],
            "bank": psx_data["bank"],
            "onGround": psx_data["onGround"],
            "slew": False,
            "inReplayMode": False,
            "paused": False,
            "enginesRunning": True,
            "simAbbreviation": "msfs",
            "simVersion": "1.39.9.0"
        },
        "name": "POSITION_UPDATE",
        "type": "STREAM"
    }


get_configuration = {
    "data": {},
    "name": "GET_CONFIGURATION",
    "type": "MESSAGE",
    "seq_id": 0
}


psx = connect_with_retry(PSX_HOST, PSX_PORT, "PSX")
volanta = connect_with_retry(VOLANTA_HOST, VOLANTA_PORT, "Volanta")

try:
    psx.sendall(b"demand=Qi271\n")
    psx.sendall(b"demand=Qi219\n")

    psx.setblocking(False)

    send_json(volanta, get_configuration)
    print("===============================================================")

    time.sleep(0.5)

    latest_psx_data = None
    latest_groundspeed = 0
    latest_altitude_agl = 0
    latest_vertical_speed = 0
    latest_squawk = "0000"
    latest_on_ground = 0

    previous_altitude_ft = None
    previous_altitude_time = None

    psx_buffer = ""

    volanta_status = "Idle..."
    volanta_status_until = 0

    last_send_time = 0
    last_psx_print = 0

    while True:
        now = time.time()

        if volanta_status_until and now >= volanta_status_until:
            volanta_status = "Idle..."
            volanta_status_until = 0

        readable, _, _ = select.select([psx], [], [], 0.1)

        if psx in readable:
            data = psx.recv(4096)

            if not data:
                print("\nPSX disconnected")
                break

            psx_buffer += data.decode("utf-8", errors="ignore")

            while "\n" in psx_buffer:
                line, psx_buffer = psx_buffer.split("\n", 1)
                line = line.strip()

                if line.startswith("Qi271="):
                    try:
                        latest_groundspeed = int(line.split("=", 1)[1])
                    except ValueError:
                        pass
                    continue

                if line.startswith("Qi219="):
                    try:
                        latest_altitude_agl = int(line.split("=", 1)[1])
                    except ValueError:
                        pass
                    continue

                if line.startswith("Qs118="):
                    value = line.split("=", 1)[1]

                    if len(value) >= 4 and "_" not in value[:4]:
                        latest_squawk = value[:4]

                    continue

                if line.startswith("Qs488="):
                    values = line.split("=", 1)[1].split(";")

                    if len(values) >= 3:
                        try:
                            latest_on_ground = int(values[2]) > 0
                        except ValueError:
                            pass

                    continue

                if line.startswith("Qs121="):
                    values = line.strip().split("=", 1)[1].split(";")

                    if len(values) >= 4:
                        try:
                            current_altitude_ft = int(values[3]) / 1000.0
                            current_time = time.time()

                            if previous_altitude_ft is not None and previous_altitude_time is not None:
                                elapsed = current_time - previous_altitude_time

                                if elapsed > 0:
                                    latest_vertical_speed = (
                                        (current_altitude_ft - previous_altitude_ft)
                                        / elapsed
                                    ) * 60.0

                            previous_altitude_ft = current_altitude_ft
                            previous_altitude_time = current_time

                        except ValueError:
                            pass

                parsed = parse_qs121(
                    line,
                    latest_groundspeed,
                    latest_altitude_agl,
                    latest_vertical_speed,
                    latest_squawk,
                    latest_on_ground
                )

                if parsed:
                    latest_psx_data = parsed

        if latest_psx_data and now - last_send_time >= SEND_INTERVAL:
            position_update = build_volanta_position(latest_psx_data)
            send_json(volanta, position_update)

            volanta_status = "Position update sent to Volanta..."
            volanta_status_until = now + 1

            last_send_time = now

        if latest_psx_data and now - last_psx_print >= PRINT_INTERVAL:
            print_status(volanta_status, latest_psx_data)
            last_psx_print = now

except KeyboardInterrupt:
    print("\n\nStopping...")

finally:
    try:
        psx.sendall(b"exit\n")
        time.sleep(0.5)
        print("Sent exit to PSX")
    except Exception:
        pass

    try:
        psx.close()
    except Exception:
        pass

    try:
        volanta.close()
    except Exception:
        pass

    print("Connections closed")
