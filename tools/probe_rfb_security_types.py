#!/usr/bin/env python3
"""Read only the RFB server version and advertised security types for one explicit target.

The client sends its RFB protocol version, but never selects a security type, sends credentials,
requests a framebuffer, or starts a desktop session. Reports omit the endpoint address.
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import ipaddress
import json
import re
import socket
import subprocess
import sys
from pathlib import Path
from typing import Any, Callable


ROOT = Path(__file__).resolve().parents[1]
MAX_TIMEOUT_SECONDS = 5.0
TARGET_ID_RE = re.compile(r"^[a-z0-9][a-z0-9_-]{0,31}$")
RFB_BANNER_RE = re.compile(rb"^RFB ([0-9]{3})\.([0-9]{3})\n$")
MAX_SECURITY_TYPES = 255


class ProbeError(Exception):
    def __init__(self, code: str):
        self.code = code
        super().__init__(code)


def _valid_host(host: str) -> bool:
    if not isinstance(host, str) or not host or len(host) > 253 or "%" in host:
        return False
    try:
        ipaddress.ip_address(host)
        return True
    except ValueError:
        pass
    try:
        host.encode("ascii")
    except UnicodeEncodeError:
        return False
    labels = host.rstrip(".").split(".")
    return bool(labels) and all(
        label
        and len(label) <= 63
        and re.fullmatch(r"[A-Za-z0-9](?:[A-Za-z0-9-]*[A-Za-z0-9])?", label)
        for label in labels
    )


def _recv_exact(stream: Any, size: int) -> bytes:
    if not 0 <= size <= MAX_SECURITY_TYPES:
        raise ProbeError("response_length_invalid")
    result = bytearray()
    while len(result) < size:
        chunk = stream.recv(size - len(result))
        if not chunk:
            raise ProbeError("response_truncated")
        result.extend(chunk)
    return bytes(result)


def _client_version(server_major: int, server_minor: int) -> tuple[int, int]:
    if server_major != 3 or server_minor < 3:
        raise ProbeError("rfb_version_unsupported")
    if server_minor >= 8:
        return 3, 8
    if server_minor >= 7:
        return 3, 7
    return 3, 3


def _security_response(stream: Any, client_minor: int) -> dict[str, Any]:
    if client_minor <= 3:
        selected_by_server = int.from_bytes(_recv_exact(stream, 4), "big")
        return {
            "response_kind": "server_selected_type_for_rfb_3_3",
            "server_selected_security_type": selected_by_server,
            "advertised_security_types": [],
        }
    count = _recv_exact(stream, 1)[0]
    if count == 0:
        # The server may follow with arbitrary explanatory text. Do not read or retain it.
        return {
            "response_kind": "server_offered_no_security_types",
            "server_selected_security_type": None,
            "advertised_security_types": [],
        }
    return {
        "response_kind": "server_advertised_security_types",
        "server_selected_security_type": None,
        "advertised_security_types": list(_recv_exact(stream, count)),
    }


def _git_head() -> str:
    try:
        result = subprocess.run(
            ["git", "rev-parse", "--short", "HEAD"], cwd=ROOT,
            capture_output=True, text=True, check=True,
        )
        return result.stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return "unknown"


def probe(
    host: str,
    port: int,
    target_id: str,
    timeout_seconds: float = 2.0,
    connector: Callable[..., Any] = socket.create_connection,
) -> dict[str, Any]:
    if not _valid_host(host):
        raise ProbeError("target_host_invalid")
    if type(port) is not int or not 1 <= port <= 65535:
        raise ProbeError("target_port_invalid")
    if not isinstance(target_id, str) or not TARGET_ID_RE.fullmatch(target_id):
        raise ProbeError("target_id_invalid")
    if not isinstance(timeout_seconds, (float, int)) or not 0.25 <= timeout_seconds <= MAX_TIMEOUT_SECONDS:
        raise ProbeError("timeout_out_of_range")

    started = dt.datetime.now(dt.timezone.utc)
    stream = None
    try:
        stream = connector((host, port), timeout=float(timeout_seconds))
        stream.settimeout(float(timeout_seconds))
        greeting = _recv_exact(stream, 12)
        match = RFB_BANNER_RE.fullmatch(greeting)
        if match is None:
            raise ProbeError("rfb_banner_invalid")
        server_major, server_minor = int(match.group(1)), int(match.group(2))
        client_major, client_minor = _client_version(server_major, server_minor)
        client_banner = f"RFB {client_major:03}.{client_minor:03}\n".encode("ascii")
        stream.sendall(client_banner)
        response = _security_response(stream, client_minor)
        completed = dt.datetime.now(dt.timezone.utc)
        return {
            "schema": "screenbridge.rfb-security-type-probe",
            "schema_version": 1,
            "target_id": target_id,
            "port": port,
            "observed_at_utc": started.replace(microsecond=0).isoformat().replace("+00:00", "Z"),
            "completed_at_utc": completed.replace(microsecond=0).isoformat().replace("+00:00", "Z"),
            "git_head": _git_head(),
            "tool_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
            "result": "security_types_observed",
            "server_banner": greeting.decode("ascii"),
            "client_banner_sent": client_banner.decode("ascii"),
            **response,
            "scope": {
                "endpoint_address_recorded": False,
                "security_type_selected": False,
                "credentials_sent": False,
                "authentication_attempted": False,
                "framebuffer_requested": False,
                "desktop_session_started": False,
                "session_encryption_verified": False,
            },
        }
    finally:
        if stream is not None:
            try:
                stream.close()
            except OSError:
                pass


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--host", required=True, help="one DNS name or IP; not written to report")
    parser.add_argument("--port", type=int, default=5900)
    parser.add_argument("--target-id", required=True, help="safe operator label, e.g. controlled-mac")
    parser.add_argument("--timeout-seconds", type=float, default=2.0)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--pretty", action="store_true")
    args = parser.parse_args()
    try:
        report = probe(args.host, args.port, args.target_id, args.timeout_seconds)
    except (ProbeError, OSError, TimeoutError) as error:
        code = error.code if isinstance(error, ProbeError) else (
            "connect_timeout" if isinstance(error, TimeoutError) else "connect_failed"
        )
        failure = {
            "schema": "screenbridge.rfb-security-type-probe",
            "schema_version": 1,
            "target_id": args.target_id if TARGET_ID_RE.fullmatch(args.target_id or "") else "invalid-target-id",
            "port": args.port if type(args.port) is int and 1 <= args.port <= 65535 else None,
            "observed_at_utc": dt.datetime.now(dt.timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z"),
            "git_head": _git_head(),
            "tool_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
            "result": "failed",
            "error_code": code,
            "scope": {
                "endpoint_address_recorded": False,
                "credentials_sent": False,
                "security_type_selected": False,
                "authentication_attempted": False,
                "desktop_session_started": False,
            },
        }
        report = failure
    output = json.dumps(report, indent=2 if args.pretty else None, ensure_ascii=False) + "\n"
    if args.output:
        try:
            with args.output.open("x", encoding="utf-8") as stream:
                stream.write(output)
        except FileExistsError:
            sys.stderr.write("rfb_probe_error: output_already_exists\n")
            return 2
        except OSError:
            sys.stderr.write("rfb_probe_error: output_write_failed\n")
            return 2
    else:
        sys.stdout.write(output)
    return 0 if report.get("result") == "security_types_observed" else 1


if __name__ == "__main__":
    raise SystemExit(main())
