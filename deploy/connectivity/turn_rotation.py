"""Disposable local coturn allocation/REST-secret rotation exercise.

Only generated fixture secrets enter a private temporary directory. No port is published and
all containers use an internal Docker network. Reports contain fixed reason codes, not TURN
usernames, passwords, nonces, addresses, raw packets or container logs. This is not a public
ICE/PAKE/relay test and the Python REST issuer is not the production signaling process.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import hmac
import json
import os
import secrets
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
import uuid
import zlib
from pathlib import Path
from typing import Any


MAGIC_COOKIE = 0x2112A442
ALLOCATE_REQUEST = 0x0003
ALLOCATE_SUCCESS = 0x0103
ALLOCATE_ERROR = 0x0113
USERNAME = 0x0006
MESSAGE_INTEGRITY = 0x0008
ERROR_CODE = 0x0009
LIFETIME = 0x000D
XOR_RELAYED_ADDRESS = 0x0016
REQUESTED_TRANSPORT = 0x0019
REALM = 0x0014
NONCE = 0x0015
FINGERPRINT = 0x8028
TURN_IMAGE = "coturn/coturn:4.6.3"
PROBE_IMAGE = "python:3.12-slim-bookworm"
SCOPE = "local_disposable_coturn_allocation_only"


class ProbeError(Exception):
    """Only this fixed-code exception is allowed to cross the probe output boundary."""


def attribute(kind: int, value: bytes) -> bytes:
    return struct.pack("!HH", kind, len(value)) + value + b"\0" * (-len(value) % 4)


def message(kind: int, transaction: bytes, attributes: bytes, key: bytes | None = None) -> bytes:
    if len(transaction) != 12:
        raise ValueError("invalid_transaction")
    if key is not None:
        header = struct.pack("!HHI12s", kind, len(attributes) + 24, MAGIC_COOKIE, transaction)
        digest = hmac.digest(key, header + attributes, "sha1")
        attributes += attribute(MESSAGE_INTEGRITY, digest)
    return struct.pack("!HHI12s", kind, len(attributes), MAGIC_COOKIE, transaction) + attributes


def parse_message(packet: bytes, transaction: bytes) -> tuple[int, list[tuple[int, bytes, int]]]:
    if len(packet) < 20 or len(packet) > 8192:
        raise ProbeError("stun_packet_size_invalid")
    kind, length, magic, received_transaction = struct.unpack("!HHI12s", packet[:20])
    if magic != MAGIC_COOKIE or received_transaction != transaction or length % 4 or length != len(packet) - 20:
        raise ProbeError("stun_header_invalid")
    if kind not in (ALLOCATE_SUCCESS, ALLOCATE_ERROR):
        raise ProbeError("stun_response_type_invalid")
    fields: list[tuple[int, bytes, int]] = []
    position = 20
    seen: set[int] = set()
    while position < len(packet):
        if position + 4 > len(packet):
            raise ProbeError("stun_attribute_truncated")
        field, size = struct.unpack("!HH", packet[position:position + 4])
        end = position + 4 + size
        padded = end + (-size % 4)
        if padded > len(packet):
            raise ProbeError("stun_attribute_truncated")
        if field in seen:
            raise ProbeError("stun_attribute_duplicate")
        seen.add(field)
        fields.append((field, packet[position + 4:end], position))
        position = padded
    fingerprints = [(value, offset) for field, value, offset in fields if field == FINGERPRINT]
    if len(fingerprints) != 1 or len(fingerprints[0][0]) != 4 or fields[-1][0] != FINGERPRINT:
        raise ProbeError("stun_fingerprint_missing_or_invalid")
    value, offset = fingerprints[0]
    if struct.unpack("!I", value)[0] != (zlib.crc32(packet[:offset]) ^ 0x5354554E):
        raise ProbeError("stun_fingerprint_invalid")
    return kind, fields


def verify_integrity(packet: bytes, fields: list[tuple[int, bytes, int]], key: bytes) -> bool:
    integrity = [(value, offset) for field, value, offset in fields if field == MESSAGE_INTEGRITY]
    if len(integrity) != 1 or len(integrity[0][0]) != 20:
        return False
    value, offset = integrity[0]
    if any(position > offset and field != FINGERPRINT for field, _, position in fields):
        return False  # Never trust required success/error attributes placed after the HMAC.
    # RFC 5389 section 15.4: the header length includes MESSAGE-INTEGRITY but the HMAC
    # input ends immediately before that attribute, excluding any following FINGERPRINT.
    prefix = packet[:2] + struct.pack("!H", offset + 24 - 20) + packet[4:offset]
    return hmac.compare_digest(value, hmac.digest(key, prefix, "sha1"))


def _one(fields: list[tuple[int, bytes, int]], wanted: int) -> bytes | None:
    return next((value for field, value, _ in fields if field == wanted), None)


def _error_code(fields: list[tuple[int, bytes, int]]) -> int:
    value = _one(fields, ERROR_CODE)
    if value is None or len(value) < 4 or value[0:2] != b"\0\0" or value[2] > 6 or value[3] > 99:
        raise ProbeError("stun_error_code_invalid")
    return value[2] * 100 + value[3]


def rest_credentials(secret: bytes, expires_at: int, suffix: str) -> dict[str, str | int]:
    """Same timestamp:opaque-id / base64(HMAC-SHA1(secret, username)) as turn.rs."""
    username = f"{expires_at}:{suffix}"
    password = base64.b64encode(hmac.digest(secret, username.encode("ascii"), "sha1")).decode("ascii")
    return {"username": username, "password": password, "expires_at": expires_at}


def allocation_probe(host: str, credential: dict[str, Any], timeout: float = 2.0, source_port: int = 0) -> dict[str, Any]:
    """A fresh UDP 5-tuple for every check; no permissions, channel binding or media payload."""
    username = credential.get("username")
    password = credential.get("password")
    if not isinstance(username, str) or not isinstance(password, str):
        raise ProbeError("fixture_credential_invalid")
    base = attribute(REQUESTED_TRANSPORT, b"\x11\0\0\0") + attribute(LIFETIME, struct.pack("!I", 30))
    realm: bytes | None = None
    nonce: bytes | None = None
    key: bytes | None = None
    authenticated_requests = 0
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as client:
        client.settimeout(timeout)
        client.bind(("0.0.0.0", source_port))
        client.connect((host, 3478))
        for _ in range(4):
            transaction = secrets.token_bytes(12)
            attrs = base
            if realm is not None and nonce is not None:
                try:
                    realm_text = realm.decode("utf-8")
                    key = hashlib.md5(":".join((username, realm_text, password)).encode("utf-8")).digest()
                except UnicodeError:
                    raise ProbeError("turn_realm_invalid") from None
                attrs += attribute(USERNAME, username.encode("utf-8")) + attribute(REALM, realm) + attribute(NONCE, nonce)
                authenticated_requests += 1
            request = message(ALLOCATE_REQUEST, transaction, attrs, key)
            client.send(request)
            packet = client.recv(8193)
            kind, fields = parse_message(packet, transaction)
            if kind == ALLOCATE_SUCCESS:
                if key is None or not verify_integrity(packet, fields, key):
                    raise ProbeError("allocation_response_integrity_invalid")
                relayed = _one(fields, XOR_RELAYED_ADDRESS)
                lifetime = _one(fields, LIFETIME)
                if (relayed is None or len(relayed) < 4 or relayed[0] != 0
                        or {1: 8, 2: 20}.get(relayed[1]) != len(relayed)
                        or (struct.unpack("!H", relayed[2:4])[0] ^ (MAGIC_COOKIE >> 16)) == 0):
                    raise ProbeError("allocation_relay_attribute_invalid")
                if lifetime is None or len(lifetime) != 4 or not 0 < struct.unpack("!I", lifetime)[0] <= 600:
                    raise ProbeError("allocation_lifetime_invalid")
                return {"allocated": True, "reason": "allocation_success_integrity_verified", "response_integrity": "verified"}
            code = _error_code(fields)
            challenge_realm = _one(fields, REALM)
            challenge_nonce = _one(fields, NONCE)
            if code in (401, 438):
                if not challenge_realm or not challenge_nonce or len(challenge_realm) > 512 or len(challenge_nonce) > 1024:
                    raise ProbeError("turn_auth_challenge_invalid")
                if code == 401 and authenticated_requests:
                    # An invalid/expired REST credential cannot authenticate the server's 401.
                    # Do not describe its CRC fingerprint or matching transaction as integrity.
                    if _one(fields, MESSAGE_INTEGRITY) is not None:
                        if key is None or not verify_integrity(packet, fields, key):
                            raise ProbeError("auth_rejection_integrity_invalid")
                        integrity = "verified"
                    else:
                        integrity = "unavailable_on_auth_rejection"
                    return {"allocated": False, "reason": "credential_rejected_401", "response_integrity": integrity}
                if code == 438 and (key is None or not verify_integrity(packet, fields, key)):
                    raise ProbeError("stale_nonce_response_integrity_invalid")
                realm, nonce = challenge_realm, challenge_nonce
                continue
            if key is None or not verify_integrity(packet, fields, key):
                raise ProbeError("turn_error_response_integrity_invalid")
            return {"allocated": False, "reason": "authenticated_allocation_error", "response_integrity": "verified", "error_code": code}
    raise ProbeError("turn_auth_challenge_retry_exhausted")


def _write_private(path: Path, text: str) -> None:
    descriptor = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(descriptor, "w", encoding="utf-8") as output:
        output.write(text)


def _docker(arguments: list[str], *, timeout: float = 30, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run(["docker", *arguments], capture_output=True, check=False, timeout=timeout, env=env)


def _docker_environment(directory: Path) -> dict[str, str]:
    context = _docker(["context", "show"], timeout=10)
    name = context.stdout.decode("utf-8", errors="strict").strip()
    endpoint = _docker(["context", "inspect", "--format", "{{.Endpoints.docker.Host}}", name], timeout=10)
    host = endpoint.stdout.decode("utf-8", errors="strict").strip()
    if context.returncode or endpoint.returncode or not host.startswith("unix://"):
        raise ProbeError("docker_context_not_local")
    directory.mkdir(mode=0o700)
    _write_private(directory / "config.json", '{"auths":{}}')
    env = os.environ.copy()
    env["DOCKER_CONFIG"] = str(directory)
    env["DOCKER_HOST"] = host
    for key in ("DOCKER_CONTEXT", "DOCKER_TLS_VERIFY", "DOCKER_CERT_PATH"):
        env.pop(key, None)
    return env


def _turn_config(secret: str) -> str:
    return "\n".join((
        "listening-port=3478", "listening-ip=0.0.0.0", "realm=screenbridge.rotation.test",
        "use-auth-secret", f"static-auth-secret={secret}", "fingerprint", "no-cli",
        "no-tls", "no-dtls", "no-tcp", "no-tcp-relay", "no-multicast-peers",
        "min-port=49160", "max-port=49200", "relay-threads=1", "pidfile=/tmp/turnserver.pid", "log-file=/dev/null",
        "no-stdout-log", "no-software-attribute", "",  # Never enable allow-loopback-peers.
    ))


def _run_probe(container: str, case: str, env: dict[str, str], source_port: int = 0) -> dict[str, Any]:
    result = _docker(["exec", container, "python", "/probe/turn_rotation.py", "_probe", "--case", case,
                     "--source-port", str(source_port)], timeout=12, env=env)
    try:
        value = json.loads(result.stdout)
        if not isinstance(value, dict) or set(value) - {"allocated", "reason", "response_integrity", "error_code"}:
            raise ValueError
        allowed = {"allocation_success_integrity_verified", "credential_rejected_401", "authenticated_allocation_error"}
        if (result.returncode != 0 or value.get("reason") not in allowed or type(value.get("allocated")) is not bool
                or value.get("response_integrity") not in {"verified", "unavailable_on_auth_rejection"}
                or ("error_code" in value and type(value["error_code"]) is not int)):
            raise ValueError
        return value
    except (ValueError, json.JSONDecodeError):
        raise ProbeError("allocation_probe_failed") from None


def _check(name: str, actual: dict[str, Any], expected: bool) -> dict[str, Any]:
    okay = actual.get("allocated") is expected and (
        actual.get("reason") == ("allocation_success_integrity_verified" if expected else "credential_rejected_401")
    )
    return {"check": name, "status": "pass" if okay else "fail", **actual}


def run(ttl: int = 8) -> dict[str, Any]:
    if not 3 <= ttl <= 30:
        raise ProbeError("fixture_ttl_out_of_range")
    if not shutil.which("docker"):
        raise ProbeError("docker_unavailable")
    project = "screenbridge-rotation-" + uuid.uuid4().hex[:12]
    network, turn, probe = project + "-net", project + "-turn", project + "-probe"
    checks: list[dict[str, Any]] = []
    cleanup = False
    with tempfile.TemporaryDirectory(prefix="screenbridge-turn-rotation-") as temporary:
        root = Path(temporary)
        private = root / "private"
        private.mkdir(mode=0o700)
        config = private / "turnserver.conf"
        cases_file = private / "cases.json"
        env = _docker_environment(root / "docker")
        previous_turn_id: str | None = None
        used_ports: set[int] = set()
        try:
            # No pulls or credential-helper access: both throwaway images must already be local.
            for image in (TURN_IMAGE, PROBE_IMAGE):
                if _docker(["image", "inspect", image], env=env).returncode:
                    raise ProbeError("fixture_image_not_local")
            if _docker(["network", "create", "--internal", "--label", f"screenbridge.rotation={project}", network], env=env).returncode:
                raise ProbeError("fixture_network_create_failed")
            old_secret, new_secret = secrets.token_bytes(32).hex(), secrets.token_bytes(32).hex()
            long_expiry = int(time.time()) + 180
            cases: dict[str, Any] = {
                "old": rest_credentials(old_secret.encode(), long_expiry, secrets.token_hex(16)),
                "new": rest_credentials(new_secret.encode(), long_expiry, secrets.token_hex(16)),
            }
            _write_private(config, _turn_config(old_secret))

            def probe_case(case: str) -> dict[str, Any]:
                # Each docker exec is a new process. Explicit unique source ports prevent the
                # kernel from reusing an earlier closed socket's allocation 5-tuple.
                for _ in range(32):
                    port = 20000 + secrets.randbelow(20000)
                    if port not in used_ports:
                        used_ports.add(port)
                        return _run_probe(probe, case, env, port)
                raise ProbeError("fixture_source_ports_exhausted")

            def start_turn(secret: str) -> None:
                nonlocal previous_turn_id
                _docker(["rm", "--force", turn], env=env)
                _write_private(config, _turn_config(secret))
                result = _docker([
                    "run", "--detach", "--name", turn, "--network", network,
                    "--label", f"screenbridge.rotation={project}", "--user", f"{os.getuid()}:{os.getgid()}",
                    "--read-only", "--security-opt", "no-new-privileges", "--tmpfs", "/tmp:rw,noexec,nosuid,size=8m",
                    "--mount", f"type=bind,src={private},dst=/state,readonly", "--entrypoint", "/usr/bin/turnserver",
                    TURN_IMAGE, "-c", "/state/turnserver.conf",
                ], env=env)
                if result.returncode:
                    raise ProbeError("fixture_coturn_start_failed")
                current_id = result.stdout.decode("ascii", errors="strict").strip()
                if len(current_id) != 64 or any(c not in "0123456789abcdef" for c in current_id):
                    raise ProbeError("fixture_coturn_identity_invalid")
                if current_id == previous_turn_id:
                    raise ProbeError("fixture_coturn_not_recreated")
                previous_turn_id = current_id
                identity = _docker(["inspect", "--format", "{{.State.Running}}|{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}", turn], env=env)
                running, _, address = identity.stdout.decode("ascii", errors="strict").strip().partition("|")
                if identity.returncode or running != "true" or not address:
                    logs = _docker(["logs", turn], env=env)
                    output = (logs.stdout + logs.stderr).lower()
                    if b"cannot open" in output and b"log" in output:
                        raise ProbeError("fixture_coturn_log_unwritable")
                    if b"permission denied" in output:
                        raise ProbeError("fixture_coturn_permission_denied")
                    if b"unknown" in output or b"unrecognized" in output:
                        raise ProbeError("fixture_coturn_option_unsupported")
                    if b"bind" in output:
                        raise ProbeError("fixture_coturn_bind_failed")
                    raise ProbeError("fixture_coturn_not_running")
                cases["host"] = address
                _write_private(cases_file, json.dumps(cases))
                time.sleep(0.6)

            start_turn(old_secret)
            result = _docker([
                "run", "--detach", "--name", probe, "--network", network,
                "--label", f"screenbridge.rotation={project}", "--user", f"{os.getuid()}:{os.getgid()}",
                "--read-only", "--cap-drop=ALL", "--security-opt", "no-new-privileges",
                "--mount", f"type=bind,src={private},dst=/state,readonly",
                "--mount", f"type=bind,src={Path(__file__).resolve()},dst=/probe/turn_rotation.py,readonly",
                PROBE_IMAGE, "sleep", "300",
            ], env=env)
            if result.returncode:
                raise ProbeError("fixture_probe_start_failed")
            checks.append(_check("old_pair_allocation", probe_case("old"), True))
            start_turn(new_secret)
            checks.append(_check("half_synchronized_old_issuer_new_coturn_rejected", probe_case("old"), False))
            checks.append(_check("new_pair_allocation", probe_case("new"), True))
            start_turn(old_secret)
            checks.append(_check("rollback_old_pair_allocation", probe_case("old"), True))
            checks.append(_check("rollback_rejects_new_pair", probe_case("new"), False))
            cases["short"] = rest_credentials(old_secret.encode(), int(time.time()) + ttl, secrets.token_hex(16))
            _write_private(cases_file, json.dumps(cases))
            checks.append(_check("short_fixture_before_expiry", probe_case("short"), True))
            deadline = int(cases["short"]["expires_at"]) + 2
            while time.time() < deadline:
                time.sleep(min(1, max(0, deadline - time.time())))
            checks.append(_check("short_fixture_after_expiry_rejected", probe_case("short"), False))
        except (OSError, UnicodeError, subprocess.TimeoutExpired, ProbeError) as error:
            reason = str(error) if isinstance(error, ProbeError) else "fixture_execution_failed"
            checks.append({"check": "fixture_execution", "status": "fail", "reason": reason})
        finally:
            try:
                _docker(["rm", "--force", probe, turn], env=env)
                network_removed = _docker(["network", "rm", network], env=env)
                remaining = _docker(["ps", "--all", "--quiet", "--filter", f"label=screenbridge.rotation={project}"], env=env)
                remaining_networks = _docker(["network", "ls", "--quiet", "--filter", f"label=screenbridge.rotation={project}"], env=env)
                cleanup = (
                    network_removed.returncode == 0 and remaining.returncode == 0 and not remaining.stdout.strip()
                    and remaining_networks.returncode == 0 and not remaining_networks.stdout.strip()
                )
            except (OSError, subprocess.TimeoutExpired):
                cleanup = False
    return {
        "scope": SCOPE, "ready": bool(checks) and all(row["status"] == "pass" for row in checks) and cleanup,
        "fixture_credential_lifetime_seconds": ttl, "production_credential_lifetime_seconds": 600,
        "credential_issuer": "python_fixture_matching_production_rest_hmac_algorithm",
        "production_signaling_process": "not_checked", "public_network_and_ice_pake": "not_checked",
        "permissions_channel_binding_and_relay_payload": "not_checked", "cleanup": "completed" if cleanup else "not_confirmed",
        "checks": checks,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="隔离本地 coturn allocation 与共享密钥轮换检查（不验证公网/ICE）")
    parser.add_argument("--fixture-ttl", type=int, default=8, help="仅测试短凭据的有效期，3–30秒，生产仍为600秒")
    parser.add_argument("command", nargs="?", choices=["_probe"], help=argparse.SUPPRESS)
    parser.add_argument("--case", help=argparse.SUPPRESS)
    parser.add_argument("--source-port", type=int, default=0, help=argparse.SUPPRESS)
    args = parser.parse_args()
    try:
        if args.command == "_probe":
            cases = json.loads(Path("/state/cases.json").read_text())
            if not isinstance(args.case, str) or args.case == "host" or args.case not in cases:
                raise ProbeError("fixture_case_invalid")
            if not 0 <= args.source_port <= 65535:
                raise ProbeError("fixture_source_port_invalid")
            result = allocation_probe(cases["host"], cases[args.case], source_port=args.source_port)
            print(json.dumps(result))
            return 0
        result = run(args.fixture_ttl)
    except (OSError, ValueError, KeyError, subprocess.TimeoutExpired, ProbeError):
        result = {"scope": SCOPE, "ready": False, "reason": "rotation_exercise_unavailable"}
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 0 if result.get("ready") else 1


if __name__ == "__main__":
    sys.exit(main())
