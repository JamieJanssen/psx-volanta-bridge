import os
import json
import time
import math
import socket
import select
import configparser
import subprocess

try:
    import winreg
except ImportError:
    winreg = None

CONFIG_FILE = "psx_volanta.ini"

DEFAULT_CONFIG = """[PSX]
host = 127.0.0.1
port = 10747

[VOLANTA]
host = 127.0.0.1
"""


def load_config():
    if not os.path.exists(CONFIG_FILE):
        with open(CONFIG_FILE, "w", encoding="utf-8") as f:
            f.write(DEFAULT_CONFIG)

    cfg = configparser.ConfigParser()
    cfg.read(CONFIG_FILE, encoding="utf-8")

    psx_host = cfg.get(
        "PSX",
        "host",
        fallback="127.0.0.1"
    )

    psx_port = cfg.getint(
        "PSX",
        "port",
        fallback=10747
    )

    volanta_host = cfg.get(
        "VOLANTA",
        "host",
        fallback="127.0.0.1"
    )

    return psx_host, psx_port, volanta_host


PSX_HOST, PSX_PORT, VOLANTA_HOST = load_config()

# Volanta uses a fixed local TCP port.
VOLANTA_PORT = 6746

VERSION = "1.0"

SEND_INTERVAL = 2.0

ANSI_GREEN = "\033[92m"
ANSI_RESET = "\033[0m"

if os.name == "nt":
    os.system("")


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


def send_json(sock, payload):
    msg = json.dumps(payload, separators=(",", ":")) + "\n"

    try:
        sock.sendall(msg.encode("utf-8"))
        return True

    except (BrokenPipeError, ConnectionResetError, OSError):
        return False


CONNECTION_STATUS = {
    "PSX": False,
    "Volanta": False
}


def clear_screen():
    os.system("cls" if os.name == "nt" else "clear")


def print_connected(name):
    print(f"[{name}] {ANSI_GREEN}Connected{ANSI_RESET}", flush=True)


def render_connection_screen():
    clear_screen()
    print_header()

    if CONNECTION_STATUS["PSX"]:
        print_connected("PSX")

    if CONNECTION_STATUS["Volanta"]:
        print_connected("Volanta")


def is_tcp_port_open(host, port, timeout=1.0):
    sock = None

    try:
        sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        sock.settimeout(timeout)
        sock.connect((host, port))
        return True

    except OSError:
        return False

    finally:
        try:
            if sock:
                sock.close()
        except Exception:
            pass


def get_volanta_exe_from_registry():
    if os.name != "nt" or winreg is None:
        return None

    key_path = (
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
        r"\796ea1b6-958a-57f0-828f-ddc0351d9ae7"
    )

    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key_path) as key:
            uninstall_string, _ = winreg.QueryValueEx(
                key,
                "UninstallString"
            )

        uninstall_string = uninstall_string.strip()
        marker = "Uninstall Volanta.exe"

        if marker not in uninstall_string:
            return None

        base_path = uninstall_string.split(marker, 1)[0].strip().strip('"')
        volanta_exe = os.path.join(base_path, "Volanta.exe")

        if os.path.isfile(volanta_exe):
            return volanta_exe

    except OSError:
        return None

    return None


def start_volanta_if_needed():
    if is_tcp_port_open(VOLANTA_HOST, VOLANTA_PORT):
        return

    volanta_exe = get_volanta_exe_from_registry()

    if not volanta_exe:
        return

    try:
        subprocess.Popen(
            [volanta_exe],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            close_fds=True
        )

        # Give Volanta some time to open its local TCP server.
        time.sleep(5)

    except OSError:
        pass


def connect_with_retry(host, port, name):
    while True:
        sock = None

        try:
            sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            sock.connect((host, port))

            CONNECTION_STATUS[name] = True
            render_connection_screen()

            return sock

        except KeyboardInterrupt:
            print("\nStopping during connection retry...")

            try:
                if sock:
                    sock.close()
            except Exception:
                pass

            raise

        except (ConnectionRefusedError, OSError):
            print(f"[{name}] Retry connection...")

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


def send_psx_startup_commands(sock):
    # Identify to PSX and request the values this bridge needs.
    sock.sendall(b"clientName=PSX Volanta Bridge\n")
    sock.sendall(b"demand=Qi271\n")
    sock.sendall(b"demand=Qi219\n")
    sock.sendall(b"demand=Qs483\n")
    sock.sendall(b"demand=Qs481\n")
    sock.setblocking(False)


def reconnect_psx():
    global psx
    global psx_buffer
    global previous_altitude_ft
    global previous_altitude_time
    global latest_tail_number

    CONNECTION_STATUS["PSX"] = False

    try:
        psx.close()
    except Exception:
        pass

    print("[PSX] Retry connection...")

    psx = connect_with_retry(
        PSX_HOST,
        PSX_PORT,
        "PSX"
    )

    new_tail_number = read_initial_qs0(psx)

    if new_tail_number:
        latest_tail_number = new_tail_number

    send_psx_startup_commands(psx)

    psx_buffer = ""
    previous_altitude_ft = None
    previous_altitude_time = None

    if latest_tail_number:
        send_to_volanta(
            build_volanta_aircraft_update(latest_tail_number)
        )

    return psx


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
            "enginesRunning": engines_running,
            "simAbbreviation": "msfs",
            "simVersion": "1.39.9.0"
        },
        "name": "POSITION_UPDATE",
        "type": "STREAM"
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

    if send_json(volanta, payload):
        return True


    CONNECTION_STATUS["Volanta"] = False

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

    send_psx_startup_commands(psx)

    # Start Volanta automatically if it is not already running.
    start_volanta_if_needed()

    #Connection start Volanta
    volanta = connect_with_retry(VOLANTA_HOST, VOLANTA_PORT, "Volanta")
except KeyboardInterrupt:
    print("\nStopped by user during connection.")
    raise SystemExit
    
try:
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

    last_send_time = 0

    while True:
        now = time.time()


        try:
            readable, _, _ = select.select([psx], [], [], 0.1)

        except (OSError, ValueError):
            reconnect_psx()
            continue

        if psx in readable:
            try:
                data = psx.recv(4096)

            except (ConnectionResetError, ConnectionAbortedError, OSError):
                reconnect_psx()
                continue

            if not data:
                reconnect_psx()
                continue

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

                        elif engine_state == "xxxx":
                            engines_running = False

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

                                    latest_vertical_speed = (
                                        (
                                            current_altitude_ft
                                            - previous_altitude_ft
                                        )
                                        / elapsed
                                    ) * 60.0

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


            last_send_time = now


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