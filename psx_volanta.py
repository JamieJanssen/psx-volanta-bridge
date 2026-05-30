import os
import json
import time
import math
import socket
import select
import argparse

parser = argparse.ArgumentParser()

parser.add_argument(
    "-psx",
    default="127.0.0.1",
    help="PSX IP address"
)

parser.add_argument(
    "-psxport",
    type=int,
    default=10747,
    help="PSX TCP port"
)

parser.add_argument(
    "-volanta",
    default="127.0.0.1",
    help="Volanta IP address"
)

args = parser.parse_args()

VOLANTA_HOST = args.volanta
VOLANTA_PORT = 6746

PSX_HOST = args.psx
PSX_PORT = args.psxport

VERSION = "0.9b"

SEND_INTERVAL = 3.0
PRINT_INTERVAL = 10.5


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

    try:
        sock.sendall(msg.encode("utf-8"))
        return True

    except (BrokenPipeError, ConnectionResetError, OSError):
        return False


def connect_with_retry(host, port, name):
    while True:
        sock = None

        try:
            print(f"Connecting to {name} on {host}:{port}...")

            sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            sock.connect((host, port))

            print(f"Connected to {name}")

            return sock

        except KeyboardInterrupt:
            print("\nStopping during connection retry...")

            try:
                if sock:
                    sock.close()
            except Exception:
                pass

            raise

        except (ConnectionRefusedError, OSError) as e:
            print(f"{name} not available: {e}")
            print("Retrying in 5 seconds...\n")

            try:
                if sock:
                    sock.close()
            except Exception:
                pass

            try:
                time.sleep(5)
            except KeyboardInterrupt:
                print("\nStopping during connection retry...")
                raise

def read_initial_qs0(sock, timeout=2.0):
    sock.setblocking(False)

    buffer = ""
    end_time = time.time() + timeout

    while time.time() < end_time:
        readable, _, _ = select.select([sock], [], [], 0.1)

        if sock in readable:
            data = sock.recv(4096)

            if not data:
                break

            buffer += data.decode("utf-8", errors="ignore")

            while "\n" in buffer:
                line, buffer = buffer.split("\n", 1)
                line = line.strip()

                if line.startswith("Qs0="):
                    return line.split("=", 1)[1].strip()

    return ""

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
        f"Sqwk {psx_data['squawk']}  "
        f"onGnd {psx_data['onGround']}",
        flush=True
    )
    print(
        f"Registration "
        f"{latest_tail_number}  "
        f"Engines running "
        f"{engines_running}",
        flush=True
)
    print(
        f"Landing rate "
        f"{latest_main_wheel_rate} fpm",
        flush=True
    )


def parse_qs121(
    line,
    groundspeed,
    altitude_agl_ft,
    vertical_speed,
    squawk,
    on_ground
):

    if not line.startswith("Qs121="):
        return None

    values = line.strip().split("=", 1)[1].split(";")

    if len(values) < 7:
        return None

    pitch_deg = round(math.degrees(int(values[0]) / 100000.0), 1)
    bank_deg = round(math.degrees(int(values[1]) / 100000.0), 1)
    heading_deg = round(math.degrees(float(values[2])) % 360.0, 1)
    altitude_ft = round(int(values[3]) / 1000.0, 1)
    latitude_deg = round(math.degrees(float(values[5])),6)
    longitude_deg = round(math.degrees(float(values[6])),6)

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
            "type": "STREAM",
            "name": "POSITION_UPDATE",
            "data": {
                "altitudeAmsl": psx_data["altitudeAmsl"],
                "altitudeAgl": psx_data["altitudeAgl"],
                "latitude": psx_data["latitude"],
                "longitude": psx_data["longitude"],
                "pitch": psx_data["pitch"],
                "bank": psx_data["bank"],
                "headingTrue": psx_data["headingTrue"],
                "groundSpeed": psx_data["groundSpeed"],
                "verticalSpeed": psx_data["verticalSpeed"],
                "transponder": psx_data["squawk"],
                "onGround": psx_data["onGround"],
                "slew": False,
                "paused": False,
                "inReplayMode": False,
                "enginesRunning": engines_running,
                "simAbbreviation": "msfs",
                "simVersion": "1.39.9.0"
                    }
            }


def build_volanta_landing_event(
    landing_rate_fpm,
    psx_data,
    wind_heading,
    wind_speed
):    
    return {
        "type": "STREAM",
        "name": "EVENT_LANDING",
        "data": {
            "landing_rate": landing_rate_fpm,
            "gforce": 1.0,
            "pitch": psx_data["pitch"],
            "roll": psx_data["bank"],
            "ground_speed": psx_data["groundSpeed"],
            "latitude": psx_data["latitude"],
            "longitude": psx_data["longitude"],
            "heading": psx_data["headingTrue"],
            "wind_heading": wind_heading,
            "wind_speed": wind_speed
        }
    }

def build_volanta_aircraft_update(registration):
    return {
        "type": "STREAM",
        "name": "AIRCRAFT_UPDATE",
        "data": {
            "title": "B744",
            "type": "B744",
            "model": "B744",
            "registration": registration
        }
    }

get_configuration = {
    "data": {},
    "name": "GET_CONFIGURATION",
    "type": "MESSAGE",
    "seq_id": 0
}


def send_to_volanta(payload):
    global volanta
    global volanta_status
    global volanta_status_until

    if send_json(volanta, payload):
        return True

    volanta_status = "Volanta disconnected. Reconnecting..."
    volanta_status_until = time.time() + 3

    try:
        volanta.close()
    except Exception:
        pass

    volanta = connect_with_retry(
        VOLANTA_HOST,
        VOLANTA_PORT,
        "Volanta"
    )

    send_json(volanta, get_configuration)
    time.sleep(1)

    if latest_tail_number:
        send_json(
            volanta,
            build_volanta_aircraft_update(latest_tail_number)
        )

    return send_json(volanta, payload)

try:
    #Connection start PSX and catch Qs0 for the tail-number
    psx = connect_with_retry(PSX_HOST, PSX_PORT, "PSX")
    latest_tail_number = read_initial_qs0(psx)

    #Identify to PSX
    psx.sendall(b"clientName=PSX Volanta Bridge\n")

    #Connection start Volanta
    volanta = connect_with_retry(VOLANTA_HOST, VOLANTA_PORT, "Volanta")
except KeyboardInterrupt:
    print("\nStopped by user during connection.")
    raise SystemExit
    
try:
    psx.sendall(b"demand=Qi271\n")
    psx.sendall(b"demand=Qi219\n")
    psx.sendall(b"demand=Qs483\n")
    psx.sendall(b"demand=Qs481\n")

    psx.setblocking(False)

    send_to_volanta(get_configuration)
    time.sleep(1.0)

    #Send the tail-number to Volanta for Aircraft match
    if latest_tail_number:
        send_to_volanta(
            build_volanta_aircraft_update(latest_tail_number)
        )

    time.sleep(1.0)

    latest_psx_data = None
    engines_running = False
    latest_groundspeed = 0
    latest_altitude_agl = 0
    latest_vertical_speed = 0
    latest_main_wheel_rate = 0
    latest_wind_heading = 0
    latest_wind_speed = 0
    latest_squawk = "0000"

    on_ground = True

    landing_event_sent = False
    landing_event_armed = False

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
                
                #Engines running
                if line.startswith("Qs481="):
                    try:
                        value = line.split("=", 1)[1]

                        engine_state = value[:4]

                        if engine_state == "LLLL":
                            engines_running = True
                            SEND_INTERVAL =  3.0
                            PRINT_INTERVAL = 1.5

                        elif engine_state == "xxxx":
                            engines_running = False
                            SEND_INTERVAL = 10.0
                            PRINT_INTERVAL = 5.0

                    except (ValueError, IndexError):
                        pass

                    continue
                
                #Groundspeed
                if line.startswith("Qi271="):
                    try:
                        latest_groundspeed = int(
                            line.split("=", 1)[1]
                        )
                    except ValueError:
                        pass

                    continue
                
                #Altitude AGL
                if line.startswith("Qi219="):
                    try:
                        latest_altitude_agl = int(
                            line.split("=", 1)[1]
                        )

                        on_ground = (
                            True
                            if latest_altitude_agl <= 10
                            else False
                        )

                        if latest_altitude_agl > 50:
                            landing_event_armed = True
                            landing_event_sent = False

                    except ValueError:
                        pass

                    continue
                
                #Transponder code
                if line.startswith("Qs118="):
                    value = line.split("=", 1)[1]

                    if (
                        len(value) >= 4
                        and "_" not in value[:4]
                    ):
                        latest_squawk = value[:4]

                    continue
                
                #IRS Wind Data
                if line.startswith("Qs483="):
                    try:
                        values = line.split("=", 1)[1].split(";")

                        if len(values) >= 5:
                            latest_wind_heading = int(values[3])
                            latest_wind_speed = int(values[4])

                    except (ValueError, IndexError):
                        pass

                    continue
                
                #Landing rate Main Wheel touchdown
                if line.startswith("Qs488="):
                    try:
                        values = line.split(
                            "=", 1
                        )[1].split(";")

                        if len(values) >= 3:

                            latest_main_wheel_rate = (
                                -abs(int(values[2]))
                            )

                            if (
                                latest_main_wheel_rate != 0
                                and landing_event_armed
                                and not landing_event_sent
                                and latest_psx_data
                            ):

                                landing_event = build_volanta_landing_event(
                                    latest_main_wheel_rate,
                                    latest_psx_data,
                                    latest_wind_heading,
                                    latest_wind_speed
                                )

                                send_to_volanta(landing_event)

                                volanta_status = (
                                    f"Landing event sent "
                                    f"{latest_main_wheel_rate} fpm"
                                )

                                volanta_status_until = (
                                    time.time() + 3
                                )

                                landing_event_sent = True
                                landing_event_armed = False

                    except (ValueError, IndexError):
                        pass

                    continue
                    
                #Tail number if this changes     
                if line.startswith("Qs0="):
                    new_tail_number = line.split("=", 1)[1].strip()

                    if new_tail_number and new_tail_number != latest_tail_number:
                        latest_tail_number = new_tail_number

                        aircraft_update = build_volanta_aircraft_update(
                            latest_tail_number
                        )

                        send_to_volanta(aircraft_update)

                    continue
    
                #Position, Altitude, Verticalspeed calculation
                if line.startswith("Qs121="):
                    values = line.strip().split(
                        "=", 1
                    )[1].split(";")

                    if len(values) >= 4:
                        try:
                            current_altitude_ft = (
                                int(values[3]) / 1000.0
                            )

                            current_time = time.time()

                            if (
                                previous_altitude_ft
                                is not None
                                and previous_altitude_time
                                is not None
                            ):

                                elapsed = (
                                    current_time
                                    - previous_altitude_time
                                )

                                if elapsed > 0:

                                    latest_vertical_speed = round((
                                        (
                                            current_altitude_ft
                                            - previous_altitude_ft
                                        )
                                        / elapsed
                                    ) * 60.0,1)

                                    if (
                                        -10
                                        < latest_vertical_speed
                                        < 10
                                    ):
                                        latest_vertical_speed = 0

                            previous_altitude_ft = (
                                current_altitude_ft
                            )

                            previous_altitude_time = (
                                current_time
                            )

                        except ValueError:
                            pass

                parsed = parse_qs121(
                    line,
                    latest_groundspeed,
                    latest_altitude_agl,
                    latest_vertical_speed,
                    latest_squawk,
                    on_ground
                )

                if parsed:
                    latest_psx_data = parsed

        if (
            latest_psx_data
            and now - last_send_time >= SEND_INTERVAL
        ):

            position_update = build_volanta_position(
                latest_psx_data
            )
            
            send_to_volanta(position_update)
            
            #DEBUG
            #json_message = json.dumps(
            #    position_update,
            #    separators=(",", ":")
            #)
            #
            #print(json_message)
            #DEBUG END

            volanta_status = (
                "Position update sent to Volanta..."
            )

            volanta_status_until = now + 1

            last_send_time = now

        if (
            latest_psx_data
            and now - last_psx_print >= PRINT_INTERVAL
        ):

            print_status(
                volanta_status,
                latest_psx_data
            )

            last_psx_print = now

except KeyboardInterrupt:
    print("\n\nStopping...")

finally:
    try:
        psx.sendall(b"exit\n")
        time.sleep(0.5)
        print("Sent exit to PSX")
        
        volanta.sendall(b"quit\n")
        time.sleep(0.5)
        print("Sent exit to Volanta")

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