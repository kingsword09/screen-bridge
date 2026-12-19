#!/usr/bin/env python3
"""Fixed synthetic UDP echo between this Mac and its unique connected BKL-AL20."""

from __future__ import annotations

import hashlib
import ipaddress
import json
from pathlib import Path
import selectors
import socket
import subprocess
import tempfile
import uuid

SCOPE = "targeted_mac_android_lan_udp_synthetic_echo_only"


class ProbeFailure(Exception):
    """Fixed safe reasons only."""


def command(args, timeout=10):
    try:
        return subprocess.run(args, capture_output=True, text=True, timeout=timeout, check=False)
    except (OSError, subprocess.TimeoutExpired):
        raise ProbeFailure("local_command_failed") from None


def target():
    devices = command(["adb", "devices"])
    matches = []
    for line in devices.stdout.splitlines()[1:]:
        fields = line.split()
        if len(fields) > 1 and fields[1] == "device":
            model = command(["adb", "-s", fields[0], "shell", "getprop ro.product.model"])
            if model.returncode == 0 and model.stdout.strip() == "BKL-AL20":
                matches.append(fields[0])
    if len(matches) != 1:
        raise ProbeFailure("unique_authorized_target_not_found")
    return matches[0]


def interfaces(output, android):
    result = []
    for line in output.splitlines():
        words = line.split()
        if "inet" not in words:
            continue
        index = words.index("inet")
        try:
            if android:
                value = ipaddress.IPv4Interface(words[index + 1])
            else:
                address = ipaddress.IPv4Address(words[index + 1])
                raw_mask = words[words.index("netmask") + 1]
                mask = str(ipaddress.IPv4Address(int(raw_mask, 16))) if raw_mask.startswith("0x") else raw_mask
                value = ipaddress.IPv4Interface(str(address) + "/" + mask)
        except (ValueError, IndexError):
            continue
        if not value.ip.is_loopback and not value.ip.is_link_local and not value.ip.is_unspecified:
            result.append(value)
    return list(dict.fromkeys(result))


def read_report(process, timeout=5):
    with selectors.DefaultSelector() as selector:
        selector.register(process.stdout, selectors.EVENT_READ)
        if not selector.select(timeout):
            raise ProbeFailure("android_helper_report_timeout")
    line = process.stdout.readline(512)
    try:
        value = json.loads(line)
    except (ValueError, UnicodeDecodeError):
        raise ProbeFailure("android_helper_report_invalid") from None
    if not isinstance(value, dict):
        raise ProbeFailure("android_helper_report_invalid")
    return value


def receive_fixed(local, peer, expected):
    try:
        payload, sender = local.recvfrom(128)
    except TimeoutError:
        return {"receive_seen": False, "source_matches": False, "payload_matches": False, "receive_status": "receive_timeout"}
    except OSError:
        return {"receive_seen": False, "source_matches": False, "payload_matches": False, "receive_status": "receive_failed"}
    source_matches, payload_matches = sender == peer, payload == expected
    return {"receive_seen": True, "source_matches": source_matches, "payload_matches": payload_matches,
            "receive_status": "source_tuple_mismatch" if not source_matches else "payload_mismatch" if not payload_matches else "verified"}


def stage_report(value, expected):
    fields = {"stage", "send_succeeded", "receive_seen", "source_matches", "payload_matches", "receive_status"}
    if (set(value) != fields or value["stage"] != expected
            or any(type(value[name]) is not bool for name in ("send_succeeded", "receive_seen", "source_matches", "payload_matches"))
            or value["receive_status"] not in {"receive_timeout", "receive_failed", "source_tuple_mismatch", "payload_mismatch", "verified"}):
        raise ProbeFailure("android_helper_report_invalid")
    return value


def run():
    result = {"scope": SCOPE, "ready": False, "target_model": "BKL-AL20",
              "ice_pake_media_ui_performance": "not_checked", "cleanup": "not_confirmed"}
    adb = ["adb", "-s", target()]
    api = command([*adb, "shell", "getprop ro.build.version.sdk"])
    if api.returncode or api.stdout.strip() != "29":
        raise ProbeFailure("authorized_target_api_changed")
    result["api_level"] = 29
    mac = interfaces(command(["/sbin/ifconfig"]).stdout, False)
    android = interfaces(command([*adb, "shell", "ip -o -4 addr show"]).stdout, True)
    if len(mac) != 1 or len(android) != 1 or mac[0].ip not in android[0].network or android[0].ip not in mac[0].network:
        raise ProbeFailure("unique_same_subnet_interfaces_not_found")
    result["same_ipv4_subnet"] = True
    compilers = sorted((Path.home() / "Library/Android/sdk/ndk").glob("*/toolchains/llvm/prebuilt/darwin-*/bin/aarch64-linux-android29-clang"))
    if not compilers:
        raise ProbeFailure("local_android_ndk_compiler_missing")
    compiler = compilers[-1]
    result["ndk_version"] = compiler.parents[5].name
    result["compiler_target"] = "aarch64-linux-android29"
    source = Path(__file__).with_suffix(".c")
    result["helper_source_sha256"] = hashlib.sha256(source.read_bytes()).hexdigest()
    remote = "/data/local/tmp/screenbridge-udp-" + uuid.uuid4().hex
    process, pid = None, None
    with tempfile.TemporaryDirectory(prefix="screenbridge-udp-helper-") as temporary:
        binary = Path(temporary) / "probe"
        built = command([str(compiler), "-O2", "-std=c11", "-Wall", "-Wextra", "-Werror", str(source), "-o", str(binary)], timeout=30)
        if built.returncode:
            raise ProbeFailure("android_helper_compile_failed")
        result["helper_binary_sha256"] = hashlib.sha256(binary.read_bytes()).hexdigest()
        try:
            if command([*adb, "push", str(binary), remote]).returncode:
                raise ProbeFailure("android_helper_copy_failed")
            if command([*adb, "shell", "chmod 700 " + remote]).returncode:
                raise ProbeFailure("android_helper_mode_failed")
            with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as local:
                local.bind((str(mac[0].ip), 0))
                local.settimeout(3)
                result["mac_socket_bound"] = True
                process = subprocess.Popen([*adb, "shell", "-T", remote], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
                process.stdin.write(str(android[0].ip) + " " + str(mac[0].ip) + " " + str(local.getsockname()[1]) + "\n")
                process.stdin.flush()
                initial = read_report(process)
                if (set(initial) != {"ready", "port", "pid"} or initial["ready"] is not True
                        or type(initial["port"]) is not int or not 1 <= initial["port"] <= 65535
                        or type(initial["pid"]) is not int or initial["pid"] < 1):
                    raise ProbeFailure("android_helper_start_failed")
                pid = initial["pid"]
                peer = (str(android[0].ip), initial["port"])
                result["android_socket_bound"] = True
                result["both_bind_addresses_are_enumerated_nonloopback_local_interfaces"] = True
                process.stdin.write("forward\n"); process.stdin.flush()
                forward = receive_fixed(local, peer, b"screenbridge synthetic android to mac")
                forward["send_succeeded"] = False
                if forward["receive_status"] == "verified":
                    try:
                        forward["send_succeeded"] = local.sendto(b"screenbridge synthetic mac forward reply", peer) == len(b"screenbridge synthetic mac forward reply")
                    except OSError:
                        pass
                android_forward = stage_report(read_report(process), "android_to_mac_echo")
                result["forward_android"] = android_forward
                result["forward_mac"] = forward
                result["android_to_mac_echo_verified"] = forward["receive_status"] == "verified" and forward["send_succeeded"] and android_forward["receive_status"] == "verified" and android_forward["send_succeeded"]
                process.stdin.write("reverse\n"); process.stdin.flush()
                try:
                    reverse_sent = local.sendto(b"screenbridge synthetic mac to android", peer) == len(b"screenbridge synthetic mac to android")
                except OSError:
                    reverse_sent = False
                reverse = receive_fixed(local, peer, b"screenbridge synthetic android reverse reply")
                reverse["send_succeeded"] = reverse_sent
                android_reverse = stage_report(read_report(process), "mac_to_android_echo")
                result["reverse_mac"] = reverse
                result["reverse_android"] = android_reverse
                result["mac_to_android_echo_verified"] = reverse["receive_status"] == "verified" and reverse_sent and android_reverse["receive_status"] == "verified" and android_reverse["send_succeeded"]
                process.stdin.close()
                exit_code = process.wait(timeout=5)
                result["helper_exited"] = True
                result["ready"] = exit_code == 0 and result["android_to_mac_echo_verified"] and result["mac_to_android_echo_verified"]
        except (ProbeFailure, OSError, subprocess.TimeoutExpired) as error:
            result["reason"] = str(error) if isinstance(error, ProbeFailure) else "targeted_udp_probe_failed"
        finally:
            if process and process.poll() is None:
                if pid is not None:
                    command([*adb, "shell", 'if [ "$(readlink /proc/' + str(pid) + '/exe)" = "' + remote + '" ]; then kill ' + str(pid) + '; fi'])
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill(); process.wait(timeout=5)
            removed = command([*adb, "shell", "rm -f " + remote])
            absent = command([*adb, "shell", "test ! -e " + remote])
            stopped = command([*adb, "shell", 'test "$(readlink /proc/' + str(pid) + '/exe)" != "' + remote + '"']) if pid else None
            result["cleanup"] = "completed" if removed.returncode == 0 and absent.returncode == 0 and (not stopped or stopped.returncode == 0) else "not_confirmed"
    result["ready"] = result["ready"] and result["cleanup"] == "completed"
    return result


if __name__ == "__main__":
    try:
        report = run()
    except ProbeFailure as error:
        report = {"scope": SCOPE, "ready": False, "reason": str(error)}
    print(json.dumps(report, indent=2))
    raise SystemExit(0 if report["ready"] else 1)
