"""Real signaling + coturn rotation, restricted to a disposable internal Docker network.

Credentials are obtained from the production signaling binary after its actual invite/WebSocket
pairing flow. The default 600-second lifetime is neither overridden nor simulated. Raw child
output and credentials are consumed in memory; only fixed status/progress fields are emitted.
"""

from __future__ import annotations

import base64
import hashlib
import http.client
import json
import os
import secrets
import socket
import struct
import subprocess
import sys
import tempfile
import time
import uuid
from pathlib import Path
from typing import Any

import turn_rotation as turn


ROOT = Path(__file__).resolve().parent.parent.parent
SCOPE = "local_test_deployment_real_signaling_coturn_rotation"
IMAGE = "debian:bookworm-slim"


class SignalingSocket:
    def __init__(self, connection: socket.socket, pending: bytes):
        self.connection = connection
        self.pending = bytearray(pending)

    @classmethod
    def open(cls, host: str, invite: str, role: str) -> SignalingSocket:
        if role not in ("host", "viewer"):
            raise turn.ProbeError("signal_role_invalid")
        connection = socket.create_connection((host, 8787), timeout=3)
        try:
            key = base64.b64encode(secrets.token_bytes(16)).decode("ascii")
            expected = base64.b64encode(hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
            request = (
                f"GET /v1/ice/ws?role={role} HTTP/1.1\r\nHost: signaling:8787\r\n"
                "Upgrade: websocket\r\nConnection: Upgrade\r\n"
                f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n"
                f"Authorization: Bearer {invite}\r\n\r\n"
            )
            connection.sendall(request.encode("ascii"))
            headers = bytearray()
            while b"\r\n\r\n" not in headers:
                if len(headers) > 16_384:
                    raise turn.ProbeError("signal_upgrade_too_large")
                part = connection.recv(2048)
                if not part:
                    raise turn.ProbeError("signal_upgrade_closed")
                headers.extend(part)
            block, pending = bytes(headers).split(b"\r\n\r\n", 1)
            lines = block.decode("latin-1").split("\r\n")
            values = {name.strip().lower(): value.strip() for line in lines[1:]
                      for name, separator, value in [line.partition(":")] if separator}
            if (len(lines[0].split()) < 2 or lines[0].split()[1] != "101"
                    or values.get("sec-websocket-accept") != expected
                    or values.get("upgrade", "").lower() != "websocket"
                    or "upgrade" not in {value.strip().lower() for value in values.get("connection", "").split(",")}):
                raise turn.ProbeError("signal_upgrade_invalid")
            return cls(connection, pending)
        except BaseException:
            connection.close()
            raise

    def close(self) -> None:
        self.connection.close()

    def _read(self, count: int) -> bytes:
        while len(self.pending) < count:
            part = self.connection.recv(min(8192, count - len(self.pending)))
            if not part:
                raise turn.ProbeError("signal_frame_closed")
            self.pending.extend(part)
        result = bytes(self.pending[:count])
        del self.pending[:count]
        return result

    def receive_json(self) -> dict[str, Any]:
        for _ in range(8):
            first, second = self._read(2)
            if not first & 0x80 or first & 0x70 or second & 0x80:
                raise turn.ProbeError("signal_frame_invalid")
            opcode, size = first & 15, second & 127
            if size == 126:
                size = struct.unpack("!H", self._read(2))[0]
            elif size == 127:
                size = struct.unpack("!Q", self._read(8))[0]
            if size > 8192 or (opcode >= 8 and size > 125):
                raise turn.ProbeError("signal_frame_too_large")
            payload = self._read(size)
            if opcode == 9:
                mask = secrets.token_bytes(4)
                self.connection.sendall(bytes((0x8A, 0x80 | size)) + mask
                                        + bytes(value ^ mask[index % 4] for index, value in enumerate(payload)))
                continue
            if opcode != 1:
                raise turn.ProbeError("signal_frame_opcode_invalid")
            value = json.loads(payload)
            if not isinstance(value, dict):
                raise turn.ProbeError("signal_message_invalid")
            return value
        raise turn.ProbeError("signal_message_not_received")


def _http_json(host: str, method: str, path: str, invite: str | None = None) -> tuple[int, dict[str, Any]]:
    client = http.client.HTTPConnection(host, 8787, timeout=3)
    try:
        headers = {"Accept": "application/json"}
        if invite is not None:
            headers["Authorization"] = "Bearer " + invite
        client.request(method, path, body=b"" if method == "POST" else None, headers=headers)
        response = client.getresponse()
        raw = response.read(8193)
        if len(raw) > 8192:
            raise turn.ProbeError("signal_http_body_too_large")
        value = json.loads(raw)
        if not isinstance(value, dict):
            raise turn.ProbeError("signal_http_body_invalid")
        return response.status, value
    finally:
        client.close()


def validate_credential(value: Any, now: int) -> dict[str, Any]:
    if not isinstance(value, dict) or set(value) != {"urls", "username", "credential", "expires_at_unix"}:
        raise turn.ProbeError("real_signal_credential_invalid")
    expiry = value["expires_at_unix"]
    username = value.get("username") if isinstance(value, dict) else None
    if (type(expiry) is not int or expiry - now < 597 or expiry - now > 601
            or not isinstance(username, str) or len(username) > 256
            or not username.startswith(str(expiry) + ":")
            or len(username.split(":", 1)[1]) != 32
            or any(character not in "0123456789abcdef" for character in username.split(":", 1)[1])
            or not isinstance(value["credential"], str) or len(value["credential"]) != 28
            or value["urls"] != ["turn:coturn:3478?transport=udp"]):
        raise turn.ProbeError("real_signal_lifetime_or_credential_invalid")
    try:
        if len(base64.b64decode(value["credential"], validate=True)) != 20:
            raise ValueError
    except ValueError:
        raise turn.ProbeError("real_signal_credential_encoding_invalid") from None
    return {"username": username, "password": value["credential"], "expires_at": expiry}


def issue_real_credential(host: str = "signaling") -> dict[str, Any]:
    status, invite = _http_json(host, "POST", "/v1/invites")
    code = invite.get("code")
    if status != 201 or not isinstance(code, str) or len(code) != 32 or any(c not in "0123456789abcdef" for c in code):
        raise turn.ProbeError("real_signal_invite_invalid")
    host_socket = SignalingSocket.open(host, code, "host")
    viewer_socket: SignalingSocket | None = None
    try:
        viewer_socket = SignalingSocket.open(host, code, "viewer")
        host_ready, viewer_ready = host_socket.receive_json(), viewer_socket.receive_json()
        if host_ready.get("type") != "peer_ready" or viewer_ready.get("type") != "peer_ready":
            raise turn.ProbeError("real_signal_pairing_invalid")
        now = int(time.time())
        host_credential = validate_credential(host_ready.get("turn"), now)
        viewer_credential = validate_credential(viewer_ready.get("turn"), now)
        if host_credential["username"] == viewer_credential["username"]:
            raise turn.ProbeError("real_signal_pairing_invalid")
        status, refreshed = _http_json(host, "GET", "/v1/ice/turn-credentials", code)
        if status != 200:
            raise turn.ProbeError("real_signal_refresh_failed")
        validate_credential(refreshed, int(time.time()))
        return {"host": host_credential, "viewer": viewer_credential}
    finally:
        host_socket.close()
        if viewer_socket is not None:
            viewer_socket.close()


def _issue(probe: str, env: dict[str, str]) -> dict[str, Any]:
    result = turn._docker(["exec", probe, "python", "/probe/turn_rotation_signaling.py", "_issue"], timeout=15, env=env)
    try:
        value = json.loads(result.stdout)
        if isinstance(value, dict) and value.get("error") in {
            "real_signal_credential_invalid", "real_signal_lifetime_or_credential_invalid", "real_signal_credential_encoding_invalid",
            "real_signal_invite_invalid", "signal_upgrade_too_large", "signal_upgrade_closed", "signal_upgrade_invalid",
            "signal_frame_closed", "signal_frame_invalid", "signal_frame_too_large", "signal_frame_opcode_invalid",
            "signal_message_invalid", "signal_message_not_received", "real_signal_pairing_invalid", "real_signal_refresh_failed",
        }:
            raise turn.ProbeError(value["error"])
        if result.returncode or not isinstance(value, dict) or set(value) != {"host", "viewer"}:
            raise ValueError
        now = int(time.time())
        host_credential = value["host"]
        viewer_credential = value["viewer"]
        if (not isinstance(host_credential, dict) or not isinstance(viewer_credential, dict)
                or set(host_credential) != {"username", "password", "expires_at"}
                or set(viewer_credential) != {"username", "password", "expires_at"}
                or host_credential["username"] == viewer_credential["username"]):
            raise ValueError
        for credential in (host_credential, viewer_credential):
            username = credential["username"]
            opaque_id = username.split(":", 1)[1] if isinstance(username, str) and ":" in username else ""
            try:
                decoded = base64.b64decode(credential["password"], validate=True)
            except (ValueError, TypeError):
                raise ValueError from None
            if (type(credential["expires_at"]) is not int or credential["expires_at"] - now not in range(590, 602)
                    or not isinstance(credential["username"], str) or not isinstance(credential["password"], str)):
                raise ValueError
            if (not username.startswith(str(credential["expires_at"]) + ":") or len(opaque_id) != 32
                    or any(character not in "0123456789abcdef" for character in opaque_id) or len(decoded) != 20):
                raise ValueError
        return value
    except (ValueError, json.JSONDecodeError):
        raise turn.ProbeError("real_signal_issue_probe_failed") from None


def _checked_start(arguments: list[str], env: dict[str, str], reason: str) -> str:
    result = turn._docker(arguments, env=env)
    identity = result.stdout.decode("ascii", errors="ignore").strip()
    if result.returncode or len(identity) != 64 or any(c not in "0123456789abcdef" for c in identity):
        raise turn.ProbeError(reason)
    return identity


def _health(probe: str, env: dict[str, str]) -> bool:
    command = "import urllib.request; r=urllib.request.urlopen('http://signaling:8787/healthz',timeout=1); assert r.status==200 and r.read(128)==b'{\"status\":\"ok\"}'"
    for _ in range(8):
        result = turn._docker(["exec", probe, "python", "-c", command], timeout=4, env=env)
        if result.returncode == 0:
            return True
        time.sleep(.5)
    return False


def run(binary: Path, *, wait_for_expiry: bool = True) -> dict[str, Any]:
    if not binary.is_file() or binary.read_bytes()[:4] != b"\x7fELF":
        raise turn.ProbeError("real_signal_binary_missing")
    project = "screenbridge-real-rotation-" + uuid.uuid4().hex[:12]
    network, coturn, signaling, probe = (project + suffix for suffix in ("-net", "-turn", "-signal", "-probe"))
    checks: list[dict[str, Any]] = []
    cleanup = False
    with tempfile.TemporaryDirectory(prefix="screenbridge-real-turn-rotation-") as name:
        temp = Path(name)
        private = temp / "private"
        private.mkdir(mode=0o700)
        env = turn._docker_environment(temp / "docker")
        config, cases_file, start_script = private / "turnserver.conf", private / "cases.json", private / "start-signal.sh"
        used_ports: set[int] = set()
        cases: dict[str, Any] = {"host": "coturn"}
        previous_turn: str | None = None
        previous_signal: str | None = None
        old_secret, new_secret = secrets.token_bytes(32).hex(), secrets.token_bytes(32).hex()
        try:
            for image in (turn.TURN_IMAGE, turn.PROBE_IMAGE, IMAGE):
                if turn._docker(["image", "inspect", image], env=env).returncode:
                    raise turn.ProbeError("real_signal_runtime_image_missing")
            if turn._docker(["network", "create", "--internal", "--label", f"screenbridge.rotation={project}", network], env=env).returncode:
                raise turn.ProbeError("real_rotation_network_failed")
            module = Path(__file__).resolve()
            common = ["--network", network, "--label", f"screenbridge.rotation={project}", "--user", f"{os.getuid()}:{os.getgid()}",
                      "--read-only", "--security-opt", "no-new-privileges", "--log-driver", "none"]
            _checked_start(["run", "--detach", "--name", probe, *common,
                            "--mount", f"type=bind,src={private},dst=/state,readonly",
                            "--mount", f"type=bind,src={module},dst=/probe/turn_rotation_signaling.py,readonly",
                            "--mount", f"type=bind,src={module.with_name('turn_rotation.py')},dst=/probe/turn_rotation.py,readonly",
                            turn.PROBE_IMAGE, "sleep", "1200"], env, "real_probe_start_failed")

            def start_turn(secret: str) -> None:
                nonlocal previous_turn
                turn._docker(["rm", "--force", coturn], env=env)
                turn._write_private(config, turn._turn_config(secret))
                current = _checked_start(["run", "--detach", "--name", coturn, "--network-alias", "coturn", *common,
                    "--tmpfs", "/tmp:rw,noexec,nosuid,size=8m", "--mount", f"type=bind,src={private},dst=/state,readonly",
                    "--entrypoint", "/usr/bin/turnserver", turn.TURN_IMAGE, "-c", "/state/turnserver.conf"], env, "real_coturn_start_failed")
                if current == previous_turn:
                    raise turn.ProbeError("real_coturn_recreate_not_confirmed")
                previous_turn = current
                time.sleep(.7)

            def start_signal(secret: str) -> None:
                nonlocal previous_signal
                turn._docker(["rm", "--force", signaling], env=env)
                script = ("#!/bin/sh\nset -eu\nexport SCREENBRIDGE_SIGNAL_BIND=0.0.0.0:8787\n"
                          "export SCREENBRIDGE_TURN_URLS='turn:coturn:3478?transport=udp'\n"
                          f"export SCREENBRIDGE_TURN_SHARED_SECRET='{secret}'\n"
                          "export RUST_LOG=off\nexec /usr/local/bin/screenbridge-signal\n")
                turn._write_private(start_script, script)
                current = _checked_start(["run", "--detach", "--name", signaling, "--network-alias", "signaling", *common,
                    "--mount", f"type=bind,src={private},dst=/state,readonly",
                    "--mount", f"type=bind,src={binary.resolve()},dst=/usr/local/bin/screenbridge-signal,readonly",
                    "--entrypoint", "/bin/sh", IMAGE, "/state/start-signal.sh"], env, "real_signal_start_failed")
                if current == previous_signal:
                    raise turn.ProbeError("real_signal_recreate_not_confirmed")
                previous_signal = current
                if not _health(probe, env):
                    raise turn.ProbeError("real_signal_health_failed")

            def issue(case: str) -> dict[str, Any]:
                pair = _issue(probe, env)
                cases[case] = pair["host"]
                cases[case + "_host"] = pair["host"]
                cases[case + "_viewer"] = pair["viewer"]
                turn._write_private(cases_file, json.dumps(cases))
                return pair

            def allocate(case: str, name: str, expected: bool) -> None:
                for _ in range(32):
                    port = 20000 + secrets.randbelow(20000)
                    if port not in used_ports:
                        used_ports.add(port)
                        checks.append(turn._check(name, turn._run_probe(probe, case, env, port), expected))
                        return
                raise turn.ProbeError("real_source_ports_exhausted")

            start_turn(old_secret)
            start_signal(old_secret)
            issue("old")
            allocate("old_host", "real_old_signaling_host_allocation", True)
            allocate("old_viewer", "real_old_signaling_viewer_allocation", True)
            start_turn(new_secret)
            issue("short")  # still old signaling: freshly issued, not a cached credential
            allocate("short_host", "real_old_issuer_new_coturn_host_half_sync_rejected", False)
            allocate("short_viewer", "real_old_issuer_new_coturn_viewer_half_sync_rejected", False)
            start_signal(new_secret)
            issue("new")
            allocate("new_host", "real_new_signaling_host_allocation", True)
            allocate("new_viewer", "real_new_signaling_viewer_allocation", True)
            allocate("old_host", "real_new_coturn_rejects_old_host_credential", False)
            allocate("old_viewer", "real_new_coturn_rejects_old_viewer_credential", False)
            start_signal(old_secret)
            issue("short")
            allocate("short_host", "real_rollback_signal_first_half_sync_host_rejected", False)
            allocate("short_viewer", "real_rollback_signal_first_half_sync_viewer_rejected", False)
            start_turn(old_secret)
            credential_pair = issue("old")
            credential_expiries = {
                "host": credential_pair["host"]["expires_at"],
                "viewer": credential_pair["viewer"]["expires_at"],
            }
            issued_wall_time = max(credential_expiries.values()) - 600
            allocate("old_host", "real_rollback_host_allocation", True)
            allocate("old_viewer", "real_rollback_viewer_allocation", True)
            allocate("new_host", "real_rollback_rejects_new_host_credential", False)
            allocate("new_viewer", "real_rollback_rejects_new_viewer_credential", False)
            checks.append({"check": "private_test_deployment_isolation", "status": "pass" if _isolation_checked(
                network, [coturn, signaling, probe], [old_secret, new_secret], env) else "fail"})
            if wait_for_expiry:
                started = time.monotonic()
                deadline = max(credential_expiries.values()) + 2
                while time.time() < deadline:
                    remaining = max(0, deadline - time.time())
                    running = _services_running(coturn, signaling, env)
                    print(json.dumps({"event": "rotation_expiry_wait", "scope": SCOPE,
                                      "remaining_seconds": round(remaining), "services_running": running}), flush=True)
                    if not running:
                        raise turn.ProbeError("real_rotation_service_stopped_during_expiry_wait")
                    time.sleep(min(15, remaining))
                allocate("old_host", "real_default_600_second_host_credential_expired", False)
                allocate("old_viewer", "real_default_600_second_viewer_credential_expired", False)
                checks.append({"check": "default_lifetime_elapsed", "status": "pass" if time.monotonic() - started >= 590 else "fail",
                               "elapsed_seconds": round(time.monotonic() - started, 3),
                               "issued_to_check_seconds": round(time.time() - issued_wall_time, 3),
                               "credential_expiry_unix_by_role": credential_expiries,
                               "post_check_unix": int(time.time())})
                issue("fresh")
                allocate("fresh_host", "real_fresh_host_credential_after_expiry_allocation", True)
                allocate("fresh_viewer", "real_fresh_viewer_credential_after_expiry_allocation", True)
            else:
                checks.append({"check": "default_lifetime_expiry", "status": "not_checked"})
        except (OSError, ValueError, UnicodeError, KeyError, subprocess.TimeoutExpired, turn.ProbeError) as error:
            checks.append({"check": "real_rotation_execution", "status": "fail",
                           "reason": str(error) if isinstance(error, turn.ProbeError) else "real_rotation_execution_failed"})
        finally:
            try:
                turn._docker(["rm", "--force", probe, coturn, signaling], env=env)
                removed = turn._docker(["network", "rm", network], env=env)
                containers = turn._docker(["ps", "--all", "--quiet", "--filter", f"label=screenbridge.rotation={project}"], env=env)
                networks = turn._docker(["network", "ls", "--quiet", "--filter", f"label=screenbridge.rotation={project}"], env=env)
                cleanup = removed.returncode == containers.returncode == networks.returncode == 0 and not containers.stdout.strip() and not networks.stdout.strip()
            except (OSError, subprocess.TimeoutExpired):
                cleanup = False
    return {"scope": SCOPE, "ready": bool(checks) and all(row["status"] == "pass" for row in checks) and cleanup,
            "credential_issuer": "production_rust_signaling_binary", "production_credential_lifetime_seconds": 600,
            "signaling_binary_sha256": hashlib.file_digest(binary.open("rb"), "sha256").hexdigest(),
            "credential_expiry_clock": "actual_wall_clock_no_clock_changes", "public_network_and_ice_pake": "not_checked",
            "permissions_channel_binding_and_relay_payload": "not_checked", "cleanup": "completed" if cleanup else "not_confirmed",
            "checks": checks}


def _services_running(coturn: str, signaling: str, env: dict[str, str]) -> bool:
    result = turn._docker(["inspect", "--format", "{{.State.Running}}", coturn, signaling], env=env)
    return result.returncode == 0 and result.stdout.split() == [b"true", b"true"]


def _isolation_checked(network: str, containers: list[str], secrets_to_check: list[str], env: dict[str, str]) -> bool:
    network_result = turn._docker(["network", "inspect", "--format", "{{.Internal}}", network], env=env)
    if network_result.returncode or network_result.stdout.strip() != b"true":
        return False
    result = turn._docker(["inspect", *containers], env=env)
    if result.returncode:
        return False
    try:
        rows = json.loads(result.stdout)
        if len(rows) != len(containers):
            return False
        for row in rows:
            host, config = row["HostConfig"], row["Config"]
            if (host.get("PortBindings") or not host.get("ReadonlyRootfs")
                    or host.get("LogConfig", {}).get("Type") != "none"
                    or not config.get("User") or config["User"].split(":")[0] == "0"):
                return False
            visible = json.dumps({"env": config.get("Env"), "cmd": config.get("Cmd"), "args": row.get("Args")})
            if any(secret in visible for secret in secrets_to_check):
                return False
        return True
    except (ValueError, KeyError, TypeError):
        return False


def main() -> int:
    import argparse
    parser = argparse.ArgumentParser(description="真实 signaling/coturn 隔离测试部署与默认600秒轮换演练")
    parser.add_argument("command", nargs="?", choices=["_issue"], help=argparse.SUPPRESS)
    parser.add_argument("--signal-binary", type=Path, default=ROOT / "target/connectivity-smoke/release/screenbridge-signal")
    parser.add_argument("--skip-expiry", action="store_true", help="仅诊断；不验证默认600秒到期且整体ready保持false")
    args = parser.parse_args()
    try:
        if args.command == "_issue":
            print(json.dumps(issue_real_credential()))
            return 0
        result = run(args.signal_binary, wait_for_expiry=not args.skip_expiry)
    except (OSError, ValueError, KeyError, subprocess.TimeoutExpired, turn.ProbeError) as error:
        if args.command == "_issue":
            print(json.dumps({"error": str(error) if isinstance(error, turn.ProbeError) else "signal_issue_execution_failed"}))
            return 1
        result = {"scope": SCOPE, "ready": False, "reason": "real_rotation_unavailable"}
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 0 if result.get("ready") else 1


if __name__ == "__main__":
    sys.exit(main())
