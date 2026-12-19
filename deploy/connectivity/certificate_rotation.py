#!/usr/bin/env python3
"""Exercise real local Caddy, coturn and ScreenBridge signaling TLS certificate replacement.

Every service runs in one uniquely named internal-only Compose project with no published ports.
The script refuses a remote Docker context, creates only temporary CA/leaf keys and TURN secrets,
captures all container output, and emits fixed result fields without DNS names, key material,
invites, TURN credentials or certificate fingerprints.
"""

from __future__ import annotations

import argparse
import base64
import datetime as dt
import hashlib
import http.client
import json
import os
import secrets
import shutil
import socket
import ssl
import struct
import subprocess
import sys
import tempfile
import time
import uuid
from pathlib import Path
from typing import Any

import preflight
import turn_rotation as turn


ROOT = Path(__file__).resolve().parent.parent.parent
CONNECTIVITY = ROOT / "deploy/connectivity"
SIGNAL_DNS = "signal.screenbridge.local"
TURN_DNS = "turn.screenbridge.local"
TURN_REALM = TURN_DNS
TLS_DIR = Path("/state/tls")
CADDY_PORT = 8443
TURN_TLS_PORT = 5349
TURN_UDP_PORT = 3478
PROJECT_PREFIX = "screenbridge-cert-"
SCOPE = "local_internal_real_caddy_coturn_signaling_certificate_rotation"
IMAGES = ("caddy:2.10-alpine", turn.TURN_IMAGE, turn.PROBE_IMAGE, "debian:bookworm-slim")


class CertificateRotationError(Exception):
    """Fixed safe failure reasons only."""


def _write_private(path: Path, content: str | bytes, mode: int = 0o600) -> None:
    flags = os.O_WRONLY | os.O_CREAT | os.O_TRUNC
    descriptor = os.open(path, flags, mode)
    with os.fdopen(descriptor, "wb" if isinstance(content, bytes) else "w") as output:
        output.write(content)
    path.chmod(mode)


def _docker_context() -> tuple[str, dict[str, str]]:
    docker = shutil.which("docker")
    if not docker:
        raise CertificateRotationError("docker_unavailable")
    context = subprocess.run(
        [docker, "context", "show"], capture_output=True, check=False, timeout=10
    )
    name = context.stdout.decode("utf-8", errors="strict").strip()
    endpoint = subprocess.run(
        [docker, "context", "inspect", "--format", "{{.Endpoints.docker.Host}}", name],
        capture_output=True,
        check=False,
        timeout=10,
    )
    host = endpoint.stdout.decode("utf-8", errors="strict").strip()
    if context.returncode or endpoint.returncode or not host.startswith("unix://"):
        raise CertificateRotationError("docker_context_not_local")
    config_root = Path(tempfile.mkdtemp(prefix="screenbridge-cert-docker-"))
    config_root.chmod(0o700)
    config = config_root / "config.json"
    original_config = Path(os.environ.get("DOCKER_CONFIG", str(Path.home() / ".docker"))) / "config.json"
    plugin_dirs: list[str] = []
    try:
        existing = json.loads(original_config.read_text(encoding="utf-8"))
        configured = existing.get("cliPluginsExtraDirs", [])
        if isinstance(configured, list):
            plugin_dirs = [item for item in configured if isinstance(item, str)]
    except (OSError, json.JSONDecodeError):
        pass
    # Keep only Compose plugin discovery; never copy operator auth/helper configuration.
    _write_private(config, json.dumps({"auths": {}, "cliPluginsExtraDirs": plugin_dirs}))
    env = os.environ.copy()
    env["DOCKER_CONFIG"] = str(config_root)
    env["DOCKER_HOST"] = host
    for key in (
        "DOCKER_CONTEXT",
        "DOCKER_TLS_VERIFY",
        "DOCKER_CERT_PATH",
        "COMPOSE_PROJECT_NAME",
    ):
        env.pop(key, None)
    for key in tuple(env):
        if key.startswith(("SCREENBRIDGE_", "TURN_", "SB_")):
            env.pop(key, None)
    for key in ("PRIVATE_DIR", "SIGNAL_BINARY", "HOST_UID", "HOST_GID", "CERT_PROBE_FILE",
                "PROBE_STATE", "TURN_MODULE_FILE", "RECOVERY_MODULE_FILE", "PREFLIGHT_MODULE_FILE",
                "PROBES_MODULE_FILE", "SIGNAL_DNS", "CA_FILE"):
        env.pop(key, None)
    return docker, env


def _run(
    command: list[str],
    env: dict[str, str],
    *,
    timeout: float = 60,
) -> subprocess.CompletedProcess[bytes]:
    try:
        return subprocess.run(
            command,
            env=env,
            cwd=ROOT,
            capture_output=True,
            check=False,
            timeout=timeout,
        )
    except (OSError, subprocess.TimeoutExpired):
        raise CertificateRotationError("local_stack_command_failed") from None


def _openssl(args: list[str]) -> None:
    try:
        completed = subprocess.run(
            ["openssl", *args],
            capture_output=True,
            check=False,
            timeout=60,
        )
    except (OSError, subprocess.TimeoutExpired):
        raise CertificateRotationError("openssl_certificate_generation_failed") from None
    if completed.returncode:
        raise CertificateRotationError("openssl_certificate_generation_failed")


def _generate_certificates(private: Path) -> dict[str, Any]:
    """Create a test-only root and short-lived/renewed leaves; never emit their identity."""
    ca_key = private / "ca.key"
    ca_cert = private / "ca.pem"
    _openssl(
        [
            "req",
            "-x509",
            "-newkey",
            "rsa:2048",
            "-nodes",
            "-sha256",
            "-days",
            "365",
            "-subj",
            "/CN=ScreenBridge temporary test CA",
            "-addext",
            "basicConstraints=critical,CA:TRUE",
            "-addext",
            "keyUsage=critical,keyCertSign,cRLSign",
            "-keyout",
            str(ca_key),
            "-out",
            str(ca_cert),
        ]
    )
    ca_key.chmod(0o600)
    ca_cert.chmod(0o600)
    config = private / "leaf.cnf"
    _write_private(
        config,
        "\n".join(
            (
                "[req]",
                "prompt = no",
                "distinguished_name = subject",
                "[subject]",
                "CN = ScreenBridge local TLS fixture",
                "[leaf]",
                "basicConstraints = critical,CA:FALSE",
                "keyUsage = critical,digitalSignature,keyEncipherment",
                "extendedKeyUsage = serverAuth",
                f"subjectAltName = DNS:{SIGNAL_DNS},DNS:{TURN_DNS}",
                "",
            )
        ),
    )
    result: dict[str, Any] = {"ca": ca_cert, "leaves": {}}
    for name, days in (("old", 2), ("new", 60)):
        key = private / f"{name}.key"
        csr = private / f"{name}.csr"
        cert = private / f"{name}.pem"
        _openssl(
            [
                "req",
                "-new",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-sha256",
                "-keyout",
                str(key),
                "-out",
                str(csr),
                "-config",
                str(config),
            ]
        )
        _openssl(
            [
                "x509",
                "-req",
                "-sha256",
                "-days",
                str(days),
                "-in",
                str(csr),
                "-CA",
                str(ca_cert),
                "-CAkey",
                str(ca_key),
                "-CAcreateserial",
                "-extfile",
                str(config),
                "-extensions",
                "leaf",
                "-out",
                str(cert),
            ]
        )
        key.chmod(0o600)
        csr.unlink(missing_ok=True)
        result["leaves"][name] = {"cert": cert, "key": key, "days": days}
    config.unlink(missing_ok=True)
    return result


def _preflight_snapshot(
    env_file: Path,
    certs: dict[str, Path],
    *,
    reference_time: dt.datetime | None = None,
) -> dict[str, Any]:
    """Run the existing readiness checker on the actual service certificate files."""
    result = preflight.run_preflight(
        env_file,
        CONNECTIVITY / "compose.yml",
        certs["caddy"],
        certs["turn"],
        certs["turn_key"],
        docker_bin=shutil.which("docker"),
        cert_min_valid_days=14,
    )
    if reference_time is None:
        current = result
        expired = None
    else:
        real_datetime = preflight.dt.datetime

        class FutureDateTime(real_datetime):
            @classmethod
            def now(cls, tz=None):
                return reference_time.astimezone(dt.timezone.utc)

        preflight.dt.datetime = FutureDateTime
        try:
            expired = preflight.run_preflight(
                env_file,
                CONNECTIVITY / "compose.yml",
                certs["caddy"],
                certs["turn"],
                certs["turn_key"],
                docker_bin=shutil.which("docker"),
                cert_min_valid_days=14,
            )
        finally:
            preflight.dt.datetime = real_datetime
        current = result
    checks = {row["check"]: row for row in current["checks"]}
    report: dict[str, Any] = {
        "ready": current["ready"],
        "https_reason": checks["https_certificate"]["reason"],
        "https_severity": checks["https_certificate"]["severity"],
        "turn_reason": checks["turn_certificate"]["reason"],
        "turn_severity": checks["turn_certificate"]["severity"],
    }
    if expired is not None:
        expired_checks = {row["check"]: row for row in expired["checks"]}
        report["future_expiry_ready"] = expired["ready"]
        report["future_https_reason"] = expired_checks["https_certificate"]["reason"]
        report["future_turn_reason"] = expired_checks["turn_certificate"]["reason"]
    return report


def _write_stack_files(private: Path, secret: str) -> dict[str, Path]:
    caddy_dir = private / "caddy"
    turn_dir = private / "turn"
    probe_state = private / "probe-state"
    caddy_dir.mkdir(mode=0o700)
    turn_dir.mkdir(mode=0o700)
    probe_state.mkdir(mode=0o700)
    for directory in (caddy_dir, turn_dir, probe_state):
        directory.chmod(0o700)

    caddyfile = private / "Caddyfile"
    _write_private(
        caddyfile,
        f"""https://{SIGNAL_DNS}:{CADDY_PORT} {{
\ttls {TLS_DIR}/caddy/fullchain.pem {TLS_DIR}/caddy/privkey.pem
\theader -Server
\treverse_proxy signaling:8787
}}
""",
    )
    signal_script = private / "start-signal.sh"
    _write_private(signal_script, "#!/bin/sh\nset -eu\n" +
        "export SCREENBRIDGE_SIGNAL_BIND=0.0.0.0:8787\n" +
        f"export SCREENBRIDGE_TURN_URLS='turn:{TURN_DNS}:3478?transport=udp,turns:{TURN_DNS}:5349?transport=tcp'\n" +
        f"export SCREENBRIDGE_TURN_SHARED_SECRET='{secret}'\n" +
        "export RUST_LOG=off\nexec /usr/local/bin/screenbridge-signal\n")
    turn_config = private / "turnserver.conf"
    _write_private(
        turn_config,
        "\n".join(
            (
                f"realm={TURN_REALM}",
                "listening-ip=0.0.0.0",
                f"listening-port={TURN_UDP_PORT}",
                f"tls-listening-port={TURN_TLS_PORT}",
                "use-auth-secret",
                f"static-auth-secret={secret}",
                f"cert={TLS_DIR}/turn/fullchain.pem",
                f"pkey={TLS_DIR}/turn/privkey.pem",
                "fingerprint",
                "no-cli",
                "no-multicast-peers",
                "no-tcp-relay",
                "min-port=49160",
                "max-port=49200",
                "relay-threads=1",
                "pidfile=/tmp/turnserver.pid",
                "log-file=/dev/null",
                "no-stdout-log",
                "",
            )
        ),
    )
    probe_file = private / "certificate_rotation.py"
    shutil.copy2(Path(__file__).resolve(), probe_file)
    probe_file.chmod(0o600)
    compose_file = private / "compose.yml"
    _write_private(
        compose_file,
        """services:
  signaling:
    image: debian:bookworm-slim
    user: "${HOST_UID:?required}:${HOST_GID:?required}"
    read_only: true
    cap_drop: [ALL]
    security_opt: [no-new-privileges:true]
    tmpfs:
      - /tmp:rw,noexec,nosuid,size=8m,mode=0700,uid=${HOST_UID},gid=${HOST_GID}
    volumes:
      - ${SIGNAL_BINARY:?required}:/usr/local/bin/screenbridge-signal:ro
      - ${PRIVATE_DIR}/start-signal.sh:/state/start-signal.sh:ro
    entrypoint: [/bin/sh, /state/start-signal.sh]
    networks: [isolated]
  caddy:
    image: caddy:2.10-alpine
    user: "${HOST_UID:?required}:${HOST_GID:?required}"
    read_only: true
    security_opt: [no-new-privileges:true]
    tmpfs:
      - /tmp:rw,noexec,nosuid,size=8m,mode=0700,uid=${HOST_UID},gid=${HOST_GID}
      - /data:rw,noexec,nosuid,size=8m,mode=0700,uid=${HOST_UID},gid=${HOST_GID}
      - /config:rw,noexec,nosuid,size=8m,mode=0700,uid=${HOST_UID},gid=${HOST_GID}
    volumes:
      - ${PRIVATE_DIR:?required}/Caddyfile:/etc/caddy/Caddyfile:ro
      - ${PRIVATE_DIR}/caddy:/state/tls/caddy:ro
    command: [caddy, run, --config, /etc/caddy/Caddyfile, --adapter, caddyfile]
    depends_on: [signaling]
    networks:
      isolated:
        aliases: ["${SIGNAL_DNS:?required}"]
  coturn:
    image: coturn/coturn:4.6.3
    user: "${HOST_UID:?required}:${HOST_GID:?required}"
    read_only: true
    security_opt: [no-new-privileges:true]
    tmpfs:
      - /tmp:rw,noexec,nosuid,size=8m,mode=0700,uid=${HOST_UID},gid=${HOST_GID}
    volumes:
      - ${PRIVATE_DIR}/turnserver.conf:/etc/coturn/turnserver.conf:ro
      - ${PRIVATE_DIR}/turn:/state/tls/turn:ro
    entrypoint: [/usr/bin/turnserver]
    command: [-c, /etc/coturn/turnserver.conf]
    networks:
      isolated:
        aliases: ["${TURN_DNS:?required}"]
  probe:
    image: python:3.12-slim-bookworm
    user: "${HOST_UID}:${HOST_GID}"
    read_only: true
    cap_drop: [ALL]
    security_opt: [no-new-privileges:true]
    tmpfs:
      - /tmp:rw,noexec,nosuid,size=8m,mode=0700,uid=${HOST_UID},gid=${HOST_GID}
    volumes:
      - ${PROBE_STATE}:/state:ro
      - ${CERT_PROBE_FILE}:/probe/certificate_rotation.py:ro
      - ${TURN_MODULE_FILE}:/probe/turn_rotation.py:ro
      - ${RECOVERY_MODULE_FILE}:/probe/recovery_checks.py:ro
      - ${PREFLIGHT_MODULE_FILE}:/probe/preflight.py:ro
      - ${PROBES_MODULE_FILE}:/probe/probes.py:ro
    entrypoint: [sleep, "600"]
    networks: [isolated]
networks:
  isolated:
    internal: true
""",
    )
    return {
        "compose": compose_file,
        "caddyfile": caddyfile,
        "turn_config": turn_config,
        "turn_secret": private / "turn-secret",
        "probe": probe_file,
        "caddy_dir": caddy_dir,
        "turn_dir": turn_dir,
        "private": private,
        "probe_state": probe_state,
    }


def _install_leaf(files: dict[str, Path], leaf: dict[str, Path]) -> None:
    """Replace both service keypairs atomically, preserving private file permissions."""
    for role in ("caddy", "turn"):
        directory = files[f"{role}_dir"]
        for source_name, destination_name, mode in (
            ("cert", "fullchain.pem", 0o644),
            ("key", "privkey.pem", 0o600),
        ):
            source = leaf[source_name]
            destination = directory / destination_name
            staged = directory / (destination_name + ".next")
            shutil.copyfile(source, staged)
            staged.chmod(mode)
            os.replace(staged, destination)


def _compose(
    docker: str,
    project: str,
    env_file: Path,
    compose_file: Path,
    env: dict[str, str],
    *args: str,
    timeout: float = 90,
) -> subprocess.CompletedProcess[bytes]:
    return _run(
        [
            docker,
            "compose",
            "--project-name",
            project,
            "--env-file",
            str(env_file),
            "-f",
            str(compose_file),
            *args,
        ],
        env,
        timeout=timeout,
    )


def _safe_status(compose_result: subprocess.CompletedProcess[bytes]) -> list[dict[str, str]]:
    """Validate strict container identity output without exposing ids or names."""
    if compose_result.returncode:
        raise CertificateRotationError("container_identity_query_failed")
    try:
        raw = compose_result.stdout.decode("utf-8", errors="strict")
        try:
            values = json.loads(raw)
            if isinstance(values, dict):
                values = [values]
        except json.JSONDecodeError:
            values = [json.loads(line) for line in raw.splitlines() if line.strip()]
    except (ValueError, UnicodeDecodeError):
        raise CertificateRotationError("container_identity_output_invalid") from None
    if not isinstance(values, list):
        raise CertificateRotationError("container_identity_output_invalid")
    result: list[dict[str, str]] = []
    for item in values:
        if not isinstance(item, dict) or item.get("Service") not in {"caddy", "coturn", "signaling", "probe"}:
            raise CertificateRotationError("container_identity_output_invalid")
        container_id = item.get("ID")
        if not isinstance(container_id, str) or not container_id:
            raise CertificateRotationError("container_identity_output_invalid")
        result.append(
            {
                "service": item["Service"],
                "id": container_id,
                "state": str(item.get("State", "")),
            }
        )
    return result


def _container_snapshot(
    docker: str, project: str, env_file: Path, compose_file: Path, env: dict[str, str]
) -> dict[str, dict[str, str]]:
    result = _compose(
        docker,
        project,
        env_file,
        compose_file,
        env,
        "ps",
        "--all",
        "--format",
        "json",
        timeout=20,
    )
    return {item["service"]: item for item in _safe_status(result)}


def _startup_service_statuses(
    docker: str, project: str, env_file: Path, compose_file: Path, env: dict[str, str]
) -> list[dict[str, Any]]:
    """Return only a strict allowlist of service state and numeric exit code."""
    result = _compose(
        docker, project, env_file, compose_file, env, "ps", "--all", "--format", "json", timeout=20
    )
    if result.returncode:
        return []
    rows = _safe_status(result)
    statuses: list[dict[str, Any]] = []
    for row in rows:
        inspected = _run(
            [docker, "inspect", "--format", "{{.State.Status}} {{.State.ExitCode}}", row["id"]],
            env, timeout=10,
        )
        if inspected.returncode:
            continue
        try:
            state, exit_code = inspected.stdout.decode("ascii", errors="strict").strip().split()
            if state not in {"created", "restarting", "running", "removing", "paused", "exited", "dead"}:
                continue
            code = int(exit_code)
            if not -1 <= code <= 255:
                continue
            statuses.append({"service": row["service"], "state": state, "exit_code": code})
        except (UnicodeError, ValueError):
            continue
    return statuses


def _compose_config_check(
    docker: str, project: str, env_file: Path, compose_file: Path, env: dict[str, str]
) -> None:
    # Compose config contains the generated shared secret. Keep stdout in memory and only inspect
    # structural invariants; never log or persist the expanded JSON.
    result = _compose(
        docker, project, env_file, compose_file, env, "config", "--format", "json", timeout=30
    )
    if result.returncode:
        raise CertificateRotationError("internal_stack_configuration_invalid")
    try:
        config = json.loads(result.stdout)
        services = config["services"]
        network = config["networks"]["isolated"]
        published = any(service.get("ports") for service in services.values())
        users = {name: service.get("user") for name, service in services.items()}
        if set(services) != {"signaling", "caddy", "coturn", "probe"}:
            raise ValueError
        if published or not network.get("internal") or any(not value or value == "0:0" for value in users.values()):
            raise ValueError
        coturn_user = users["coturn"].split(":", 1)[0]
        if coturn_user == "0":
            raise ValueError
    except (ValueError, KeyError, TypeError, AttributeError):
        raise CertificateRotationError("internal_stack_security_configuration_invalid") from None


def _service_restart(
    docker: str,
    project: str,
    env_file: Path,
    compose_file: Path,
    env: dict[str, str],
) -> bool:
    before = _container_snapshot(docker, project, env_file, compose_file, env)
    if set(before) != {"signaling", "caddy", "coturn", "probe"}:
        return False
    result = _compose(
        docker,
        project,
        env_file,
        compose_file,
        env,
        "up",
        "--detach",
        "--no-deps",
        "--force-recreate",
        "caddy",
        "coturn",
        timeout=60,
    )
    if result.returncode:
        return False
    after = _container_snapshot(docker, project, env_file, compose_file, env)
    return all(
        before[name]["id"] != after[name]["id"] and after[name]["state"] == "running"
        for name in ("caddy", "coturn")
    ) and before["signaling"]["id"] == after["signaling"]["id"]


def _openssl_verify(cert: Path, ca: Path, dns: str) -> tuple[bool, bool]:
    command = [
        "openssl",
        "verify",
        "-CAfile",
        str(ca),
        "-verify_hostname",
        dns,
        str(cert),
    ]
    try:
        result = subprocess.run(command, capture_output=True, check=False, timeout=15)
    except (OSError, subprocess.TimeoutExpired):
        return False, False
    return result.returncode == 0, result.returncode == 0


def _read_tls_frame(connection: ssl.SSLSocket) -> bytes:
    header = bytearray()
    while len(header) < 20:
        block = connection.recv(20 - len(header))
        if not block:
            raise CertificateRotationError("turn_tls_frame_truncated")
        header.extend(block)
    length = struct.unpack("!H", header[2:4])[0]
    if length % 4 or length > 8192 - 20:
        raise CertificateRotationError("turn_tls_frame_size_invalid")
    body = bytearray()
    while len(body) < length:
        block = connection.recv(length - len(body))
        if not block:
            raise CertificateRotationError("turn_tls_frame_truncated")
        body.extend(block)
    return bytes(header + body)


def _tls_turn_allocate(host: str, ca_file: Path, credentials: dict[str, Any]) -> dict[str, Any]:
    """Verify coturn TLS and use turn_rotation's STUN/MESSAGE-INTEGRITY implementation."""
    username = credentials.get("username")
    password = credentials.get("credential")
    urls = credentials.get("urls")
    expiry = credentials.get("expires_at_unix")
    if (
        not isinstance(username, str)
        or not username
        or not isinstance(password, str)
        or not password
        or urls != [f"turn:{TURN_DNS}:3478?transport=udp", f"turns:{TURN_DNS}:5349?transport=tcp"]
        or type(expiry) is not int
        or expiry <= int(time.time())
    ):
        raise CertificateRotationError("real_signaling_turn_credential_invalid")
    context = ssl.create_default_context(cafile=str(ca_file))
    if not context.check_hostname or context.verify_mode != ssl.CERT_REQUIRED:
        raise CertificateRotationError("tls_verification_not_strict")
    try:
        raw = socket.create_connection((host, TURN_TLS_PORT), timeout=5)
        connection = context.wrap_socket(raw, server_hostname=TURN_DNS)
        connection.settimeout(5)
    except (OSError, ssl.SSLError, TimeoutError):
        raise CertificateRotationError("turn_tls_connection_failed") from None
    with connection:
        cert = connection.getpeercert()
        sans = {name for kind, name in cert.get("subjectAltName", ()) if kind == "DNS"}
        now = time.time()
        not_before = ssl.cert_time_to_seconds(cert.get("notBefore", ""))
        not_after = ssl.cert_time_to_seconds(cert.get("notAfter", ""))
        if TURN_DNS not in sans or not_before > now or not_after <= now:
            raise CertificateRotationError("turn_tls_peer_certificate_invalid")
        leaf_hash = hashlib.sha256(connection.getpeercert(binary_form=True)).hexdigest()

        def exchange(transaction: bytes, attributes: bytes, key: bytes | None = None):
            connection.sendall(turn.message(turn.ALLOCATE_REQUEST, transaction, attributes, key))
            packet = _read_tls_frame(connection)
            response_type, fields = turn.parse_message(packet, transaction)
            return packet, response_type, fields

        base = turn.attribute(turn.REQUESTED_TRANSPORT, b"\x11\0\0\0")
        base += turn.attribute(turn.LIFETIME, struct.pack("!I", 60))
        first_transaction = secrets.token_bytes(12)
        _packet, kind, fields = exchange(first_transaction, base)
        if kind != turn.ALLOCATE_ERROR or turn._error_code(fields) != 401:
            raise CertificateRotationError("turn_tls_auth_challenge_invalid")
        realm = turn._one(fields, turn.REALM)
        nonce = turn._one(fields, turn.NONCE)
        if realm != TURN_REALM.encode("ascii") or not nonce:
            raise CertificateRotationError("turn_tls_auth_challenge_invalid")
        key = hashlib.md5(f"{username}:{TURN_REALM}:{password}".encode("utf-8")).digest()
        transaction = secrets.token_bytes(12)
        attrs = (
            base
            + turn.attribute(turn.USERNAME, username.encode("utf-8"))
            + turn.attribute(turn.REALM, realm)
            + turn.attribute(turn.NONCE, nonce)
        )
        packet, kind, fields = exchange(transaction, attrs, key)
        if kind != turn.ALLOCATE_SUCCESS or not turn.verify_integrity(packet, fields, key):
            raise CertificateRotationError("turn_tls_allocation_rejected")
        relayed = turn._one(fields, turn.XOR_RELAYED_ADDRESS)
        lifetime = turn._one(fields, turn.LIFETIME)
        if (
            relayed is None
            or len(relayed) not in (8, 20)
            or relayed[0] != 0
            or (struct.unpack("!H", relayed[2:4])[0] ^ (turn.MAGIC_COOKIE >> 16)) == 0
            or lifetime is None
            or len(lifetime) != 4
            or not 0 < struct.unpack("!I", lifetime)[0] <= 600
        ):
            raise CertificateRotationError("turn_tls_allocation_attributes_invalid")
        return {
            "tls_verified": True,
            "allocation_verified": True,
            "leaf_hash": leaf_hash,
        }


def _certificate_probe(ca_file: Path) -> dict[str, Any]:
    """Verify Caddy HTTPS/WSS TLS, real invite+peer pairing, and coturn TLS Allocate."""
    context = ssl.create_default_context(cafile=str(ca_file))
    if context.verify_mode != ssl.CERT_REQUIRED or not context.check_hostname:
        raise CertificateRotationError("tls_verification_not_strict")
    host_socket = None
    viewer_socket = None
    stage = "caddy_tls_connection"

    def tls_connection(service: str, port: int, server_name: str) -> ssl.SSLSocket:
        raw = socket.create_connection((service, port), timeout=5)
        try:
            connection = context.wrap_socket(raw, server_hostname=server_name)
            connection.settimeout(5)
            cert = connection.getpeercert()
            sans = {name for kind, name in cert.get("subjectAltName", ()) if kind == "DNS"}
            now = time.time()
            if server_name not in sans or ssl.cert_time_to_seconds(cert["notBefore"]) > now or ssl.cert_time_to_seconds(cert["notAfter"]) <= now:
                connection.close()
                raise CertificateRotationError("service_certificate_validity_failed")
            return connection
        except BaseException:
            raw.close()
            raise

    try:
        https_connection = tls_connection("caddy", CADDY_PORT, SIGNAL_DNS)
        caddy_hash = hashlib.sha256(https_connection.getpeercert(binary_form=True)).hexdigest()
        # The invite is created by the real Rust signaling process behind Caddy. Keep the
        # bearer in this process and never put it in argv, logs, report JSON or persistent files.
        stage = "caddy_https_invite"
        https_connection.sendall(
            b"POST /v1/invites HTTP/1.1\r\n"
            + f"Host: {SIGNAL_DNS}:{CADDY_PORT}\r\nAccept: application/json\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".encode("ascii")
        )
        response = bytearray()
        while b"\r\n\r\n" not in response and len(response) <= 16_384:
            chunk = https_connection.recv(2048)
            if not chunk:
                break
            response.extend(chunk)
        if b"\r\n\r\n" not in response:
            raise CertificateRotationError("signaling_invite_response_invalid")
        headers, body = bytes(response).split(b"\r\n\r\n", 1)
        status_line = headers.split(b"\r\n", 1)[0].split()
        if len(status_line) < 2 or status_line[1] != b"201":
            raise CertificateRotationError("signaling_invite_creation_failed")
        header_map = {}
        for line in headers.split(b"\r\n")[1:]:
            name, separator, value = line.partition(b":")
            if separator:
                header_map[name.strip().lower()] = value.strip()
        body_length = int(header_map.get(b"content-length", b"0"))
        if not 0 < body_length <= 4096:
            raise CertificateRotationError("signaling_invite_response_invalid")
        while len(body) < body_length:
            block = https_connection.recv(body_length - len(body))
            if not block:
                raise CertificateRotationError("signaling_invite_response_invalid")
            body += block
        invite_json = json.loads(body[:body_length])
        invite = invite_json.get("code") if isinstance(invite_json, dict) else None
        if not isinstance(invite, str) or len(invite) != 32 or any(c not in "0123456789abcdef" for c in invite):
            raise CertificateRotationError("signaling_invite_response_invalid")
        https_connection.close()

        stage = "caddy_wss_pairing"
        from recovery_checks import ProbeWebSocket

        wss_origin = f"wss://{SIGNAL_DNS}:{CADDY_PORT}"
        host_socket = ProbeWebSocket.open(wss_origin, invite, "host", context)
        viewer_socket = ProbeWebSocket.open(wss_origin, invite, "viewer", context)
        wss_hash = hashlib.sha256(host_socket.connection.getpeercert(binary_form=True)).hexdigest()
        viewer_wss_hash = hashlib.sha256(viewer_socket.connection.getpeercert(binary_form=True)).hexdigest()
        host_payload = host_socket.receive_json()
        viewer_payload = viewer_socket.receive_json()
        if (
            host_payload.get("type") != "peer_ready"
            or viewer_payload.get("type") != "peer_ready"
            or not isinstance(host_payload.get("turn"), dict)
            or not isinstance(viewer_payload.get("turn"), dict)
        ):
            raise CertificateRotationError("signaling_peer_pairing_failed")
        host_socket.close()
        viewer_socket.close()
        host_socket = None
        viewer_socket = None

        stage = "coturn_tls_allocation"
        turn_result = _tls_turn_allocate("coturn", Path("/state/ca.pem"), host_payload["turn"])
        if not turn_result["tls_verified"] or not turn_result["allocation_verified"]:
            raise CertificateRotationError("turn_tls_allocation_failed")
        return {
            "caddy_tls_verified": True,
            "wss_upgrade_and_real_peer_pairing_verified": True,
            "coturn_tls_and_allocate_verified": True,
            "caddy_leaf_hash": caddy_hash,
            "wss_leaf_hash": wss_hash,
            "viewer_wss_leaf_hash": viewer_wss_hash,
            "turn_leaf_hash": turn_result["leaf_hash"],
        }
    except (OSError, ValueError, KeyError, IndexError, json.JSONDecodeError, ssl.SSLError, TimeoutError, turn.ProbeError):
        safe_reason = {
            "caddy_tls_connection": "caddy_tls_connection_failed",
            "caddy_https_invite": "caddy_https_invite_failed",
            "caddy_wss_pairing": "caddy_wss_pairing_failed",
            "coturn_tls_allocation": "coturn_tls_allocation_failed",
        }.get(stage, "local_service_probe_failed")
        raise CertificateRotationError(safe_reason) from None
    finally:
        if host_socket is not None:
            host_socket.close()
        if viewer_socket is not None:
            viewer_socket.close()


def _probe_cli() -> int:
    try:
        result = _certificate_probe(Path("/state/ca.pem"))
        print(json.dumps(result, separators=(",", ":")))
        return 0
    except CertificateRotationError as error:
        print(json.dumps({"error": str(error)}))
        return 1


if __name__ == "__main__" and len(sys.argv) > 1 and sys.argv[1] == "_probe":
    sys.exit(_probe_cli())
def _fingerprint_file(path: Path) -> str:
    try:
        der = ssl.PEM_cert_to_DER_cert(path.read_text(encoding="ascii"))
    except (OSError, UnicodeError, ValueError):
        raise CertificateRotationError("local_certificate_invalid") from None
    return hashlib.sha256(der).hexdigest()


def _compose_run(docker: str, project: str, env_file: Path, compose_file: Path,
                env: dict[str, str], *args: str, timeout: float = 90) -> subprocess.CompletedProcess[bytes]:
    return _run([docker, "compose", "--project-name", project, "--env-file", str(env_file),
                 "-f", str(compose_file), *args], env, timeout=timeout)


def _snapshot(docker: str, project: str, env_file: Path, compose_file: Path,
              env: dict[str, str]) -> dict[str, dict[str, str]]:
    result = _compose_run(docker, project, env_file, compose_file, env,
                          "ps", "--all", "--format", "json", timeout=20)
    return {row["service"]: {"id": row["id"], "state": row["state"]}
            for row in _safe_status(result)}


def _replace_tls_services(docker: str, project: str, env_file: Path, compose_file: Path,
                          env: dict[str, str]) -> tuple[dict[str, str], dict[str, str]]:
    before = _snapshot(docker, project, env_file, compose_file, env)
    if set(before) != {"signaling", "caddy", "coturn", "probe"}:
        raise CertificateRotationError("internal_service_set_invalid")
    result = _compose_run(docker, project, env_file, compose_file, env,
                          "up", "--detach", "--no-deps", "--force-recreate", "caddy", "coturn", timeout=60)
    if result.returncode:
        raise CertificateRotationError("tls_services_recreate_failed")
    after = _snapshot(docker, project, env_file, compose_file, env)
    if (after.get("caddy", {}).get("state") != "running"
            or after.get("coturn", {}).get("state") != "running"
            or after.get("caddy", {}).get("id") == before["caddy"]["id"]
            or after.get("coturn", {}).get("id") == before["coturn"]["id"]
            or after.get("signaling", {}).get("id") != before["signaling"]["id"]):
        raise CertificateRotationError("tls_service_identity_transition_invalid")
    return ({name: item["id"] for name, item in before.items()},
            {name: item["id"] for name, item in after.items()})


def _preflight_for_files(env_file: Path, files: dict[str, Path], *, now: dt.datetime | None = None) -> dict[str, Any]:
    def evaluate():
        checks = []
        for name, cert, dns in (("https_certificate", files["caddy_cert"], SIGNAL_DNS),
                                ("turn_certificate", files["turn_cert"], TURN_DNS)):
            okay, reason = preflight._check_certificate(cert, dns, min_valid_days=14)
            checks.append({"check": name, "status": "pass" if okay else "fail", "reason": reason,
                           "severity": "info" if okay else ("warning" if reason == "certificate_expires_soon" else "error")})
        key_ok, key_reason = preflight._turn_key_matches(files["turn_cert"], files["turn_key"])
        checks.append({"check": "turn_private_key", "status": "pass" if key_ok else "fail", "reason": key_reason})
        return {"ready": all(row["status"] == "pass" for row in checks), "checks": checks,
                "scope": "test_leaf_certificate_readiness_only"}
    if now is None:
        return evaluate()
    real_datetime = preflight.dt.datetime
    class Clock(real_datetime):
        @classmethod
        def now(cls, tz=None):
            return now.astimezone(dt.timezone.utc)
    preflight.dt.datetime = Clock
    try:
        return evaluate()
    finally:
        preflight.dt.datetime = real_datetime


def _phase_probe(docker: str, project: str, env_file: Path, compose_file: Path,
                 env: dict[str, str]) -> dict[str, Any]:
    result = _compose_run(docker, project, env_file, compose_file, env,
                          "run", "--rm", "--no-deps", "--entrypoint", "python", "probe",
                                      "/probe/certificate_rotation.py", "_probe", timeout=45)
    if result.returncode:
        raise CertificateRotationError("real_service_tls_probe_failed")
    try:
        observed = json.loads(result.stdout)
    except (ValueError, UnicodeDecodeError):
        raise CertificateRotationError("real_service_tls_probe_output_invalid") from None
    required = ("caddy_tls_verified", "wss_upgrade_and_real_peer_pairing_verified",
                "coturn_tls_and_allocate_verified")
    if not isinstance(observed, dict) or any(observed.get(key) is not True for key in required):
        raise CertificateRotationError("real_service_tls_probe_incomplete")
    fingerprints = [observed.get(key) for key in
                   ("caddy_leaf_hash", "wss_leaf_hash", "viewer_wss_leaf_hash", "turn_leaf_hash")]
    if any(not isinstance(item, str) or len(item) != 64 for item in fingerprints):
        raise CertificateRotationError("live_certificate_fingerprint_invalid")
    if len(set(fingerprints[:3])) != 1:
        raise CertificateRotationError("caddy_wss_certificate_disagreement")
    return {"caddy_wss": fingerprints[0], "turn_tls": fingerprints[3]}


def _safe_phase(name: str, before: dict[str, Any], current: dict[str, Any],
                before_ids: dict[str, str] | None = None, after_ids: dict[str, str] | None = None) -> dict[str, Any]:
    item = {"check": name, "status": "pass", "caddy_wss_certificate_chain_san_time_verified": True,
            "turn_tls_certificate_chain_san_time_verified": True,
            "real_signaling_invite_and_two_peer_wss_101_verified": True,
            "turn_stun_tls_allocate_message_integrity_verified": True,
            "caddy_https_wss_leaf_matches": current["caddy_wss"] == current["turn_tls"]}
    if not item["caddy_https_wss_leaf_matches"]:
        raise CertificateRotationError("service_leaf_pair_mismatch")
    if before_ids is not None and after_ids is not None:
        item["caddy_coturn_recreated"] = (
            before_ids["caddy"] != after_ids["caddy"] and before_ids["coturn"] != after_ids["coturn"])
        item["signaling_container_not_recreated"] = before_ids["signaling"] == after_ids["signaling"]
        if not item["caddy_coturn_recreated"] or not item["signaling_container_not_recreated"]:
            raise CertificateRotationError("service_recreate_scope_invalid")
    if before:
        item["certificate_identity_changed"] = before != current
        if before == current:
            raise CertificateRotationError("certificate_identity_did_not_change")
    return item


def _cleanup_project(docker: str, project: str, env_file: Path, compose_file: Path,
                     env: dict[str, str], attempted_start: bool) -> bool:
    okay = True
    if attempted_start:
        try:
            stopped = _compose_run(docker, project, env_file, compose_file, env,
                                   "down", "--volumes", "--remove-orphans", timeout=60)
            okay = stopped.returncode == 0
        except CertificateRotationError:
            okay = False
    project_filter = f"label=com.docker.compose.project={project}"
    for args in (["ps", "--all", "--quiet", "--filter", project_filter],
                 ["network", "ls", "--quiet", "--filter", project_filter]):
        try:
            observed = _run([docker, *args], env, timeout=15)
            okay = observed.returncode == 0 and not observed.stdout.strip() and okay
        except CertificateRotationError:
            okay = False
    return okay


def run_rotation(signal_binary: Path) -> dict[str, Any]:
    docker, docker_env = _docker_context()
    docker_config = Path(docker_env["DOCKER_CONFIG"])
    try:
        return _run_rotation_with_context(signal_binary, docker, docker_env)
    finally:
        shutil.rmtree(docker_config, ignore_errors=True)


def _run_rotation_with_context(signal_binary: Path, docker: str, docker_env: dict[str, str]) -> dict[str, Any]:
    project = PROJECT_PREFIX + uuid.uuid4().hex[:12]
    checks: list[dict[str, Any]] = []
    started = False
    cleanup_ok = True
    with tempfile.TemporaryDirectory(prefix="screenbridge-certificate-rotation-", dir="/private/tmp" if Path("/private/tmp").is_dir() else None) as temp_name:
        temp = Path(temp_name)
        private = temp / "private"
        private.mkdir(mode=0o700)
        private.chmod(0o700)
        if not signal_binary.is_file() or signal_binary.read_bytes()[:4] != b"\x7fELF":
            raise CertificateRotationError("current_linux_signaling_binary_missing")
        for image in IMAGES:
            result = _run([docker, "image", "inspect", image], docker_env, timeout=15)
            if result.returncode:
                raise CertificateRotationError("test_image_not_local")
        generated = _generate_certificates(private)
        ca_file = generated["ca"]
        old_leaf, new_leaf = generated["leaves"]["old"], generated["leaves"]["new"]
        secret = secrets.token_bytes(32).hex()
        files = _write_stack_files(private, secret)
        env_file = private / "rotation.env"
        shutil.copyfile(ca_file, files["probe_state"] / "ca.pem")
        (files["probe_state"] / "ca.pem").chmod(0o600)
        values = [
            f"TURN_SHARED_SECRET={secret}", f"SCREENBRIDGE_SIGNAL_DOMAIN={SIGNAL_DNS}",
            f"SCREENBRIDGE_SIGNAL_URL=wss://{SIGNAL_DNS}", f"TURN_REALM={TURN_REALM}",
            "TURN_EXTERNAL_IP=8.8.8.8",
            f"SCREENBRIDGE_TURN_URLS=stun:{TURN_DNS}:3478,turn:{TURN_DNS}:3478?transport=udp,turns:{TURN_DNS}:5349?transport=tcp",
            f"SIGNAL_DNS={SIGNAL_DNS}", f"TURN_DNS={TURN_DNS}", f"PRIVATE_DIR={private}",
            f"SIGNAL_BINARY={signal_binary.resolve()}", f"HOST_UID={os.getuid()}", f"HOST_GID={os.getgid()}",
            f"CERT_PROBE_FILE={Path(__file__).resolve()}", f"TURN_MODULE_FILE={Path(turn.__file__).resolve()}",
            f"RECOVERY_MODULE_FILE={CONNECTIVITY / 'recovery_checks.py'}",
            f"PREFLIGHT_MODULE_FILE={CONNECTIVITY / 'preflight.py'}", f"PROBES_MODULE_FILE={CONNECTIVITY / 'probes.py'}",
            f"PROBE_STATE={files['probe_state']}", "",
        ]
        _write_private(env_file, "\n".join(values))
        caddy_cert = files["caddy_dir"] / "fullchain.pem"
        caddy_key = files["caddy_dir"] / "privkey.pem"
        turn_cert = files["turn_dir"] / "fullchain.pem"
        turn_key = files["turn_dir"] / "privkey.pem"
        cert_files = {"caddy_cert": caddy_cert, "turn_cert": turn_cert, "turn_key": turn_key}
        try:
            old_fingerprint = _fingerprint_file(old_leaf["cert"])
            new_fingerprint = _fingerprint_file(new_leaf["cert"])
            if old_fingerprint == new_fingerprint:
                raise CertificateRotationError("fixture_leaf_certificates_not_distinct")
    
            _install_leaf(files, old_leaf)
            old_ready = _preflight_for_files(env_file, cert_files)
            future_time = dt.datetime.now(dt.timezone.utc) + dt.timedelta(days=3)
            old_expired = _preflight_for_files(env_file, cert_files, now=future_time)
            rows = {row["check"]: row for row in old_ready["checks"]}
            expired_rows = {row["check"]: row for row in old_expired["checks"]}
            if (old_ready["ready"] or any(rows[name]["reason"] != "certificate_expires_soon" or rows[name]["severity"] != "warning"
                                          for name in ("https_certificate", "turn_certificate"))
                    or old_expired["ready"] or any(expired_rows[name]["reason"] != "certificate_expired"
                                                    for name in ("https_certificate", "turn_certificate"))):
                raise CertificateRotationError("expiry_readiness_rules_not_linked_to_old_files")
            checks.append({"check": "old_leaf_emits_warning_and_future_expiry_fails_readiness", "status": "pass",
                           "https_turn_independent": True, "sanitized": True})
    
            # Validate internal-only networking, port publication and non-root service users
            # before creating any container. Expanded config contains temporary secrets.
            _compose_config_check(docker, project, env_file, files["compose"], docker_env)
            started = True  # A failed Compose up can still create part of the unique project.
            up = _compose_run(docker, project, env_file, files["compose"], docker_env,
                              "up", "--detach", "--no-build", "signaling", "caddy", "coturn", "probe", timeout=120)
            if up.returncode:
                checks.append({
                    "check": "isolated_services_start",
                    "status": "fail",
                    "reason": "isolated_services_start_failed",
                    "service_states": _startup_service_statuses(
                        docker, project, env_file, files["compose"], docker_env
                    ),
                })
                raise CertificateRotationError("isolated_services_start_failed")
            started = True
    
            def run_probe() -> dict[str, str]:
                deadline = time.monotonic() + 15
                result = None
                while True:
                    result = _compose_run(docker, project, env_file, files["compose"], docker_env,
                                      "run", "--rm", "--no-deps", "--entrypoint", "python", "probe",
                                          "/probe/certificate_rotation.py", "_probe", timeout=45)
                    if result.returncode == 0:
                        break
                    try:
                        retry_value = json.loads(result.stdout)
                    except (ValueError, UnicodeDecodeError):
                        retry_value = None
                    retry_reason = retry_value.get("error") if isinstance(retry_value, dict) else None
                    if retry_reason not in {"caddy_tls_connection_failed", "turn_tls_connection_failed"} or time.monotonic() >= deadline:
                        break
                    time.sleep(0.3)
                if result.returncode:
                    checks.append({"check": "tls_probe_service_states", "status": "fail",
                                   "service_states": _startup_service_statuses(docker, project, env_file, files["compose"], docker_env)})
                    allowed = {
                        "turn_tls_connection_failed", "turn_tls_peer_certificate_invalid",
                        "turn_tls_auth_challenge_invalid", "turn_tls_allocation_rejected",
                        "turn_tls_allocation_attributes_invalid", "real_signaling_turn_credential_invalid",
                        "tls_verification_not_strict", "service_certificate_validity_failed",
                        "signaling_invite_response_invalid", "signaling_invite_creation_failed",
                        "signaling_peer_pairing_failed", "turn_tls_allocation_failed",
                        "local_service_probe_failed", "caddy_tls_connection_failed",
                        "caddy_https_invite_failed", "caddy_wss_pairing_failed", "coturn_tls_allocation_failed",
                        "turn_tls_frame_truncated",
                        "turn_tls_frame_size_invalid",
                    }
                    try:
                        problem = json.loads(result.stdout)
                    except (ValueError, UnicodeDecodeError):
                        problem = None
                    code = problem.get("error") if isinstance(problem, dict) else None
                    if code in allowed:
                        raise CertificateRotationError(code)
                    raise CertificateRotationError("real_service_tls_probe_failed")
                try:
                    value = json.loads(result.stdout)
                except (ValueError, UnicodeDecodeError):
                    raise CertificateRotationError("real_service_tls_probe_output_invalid") from None
                if not isinstance(value, dict) or any(value.get(k) is not True for k in (
                    "caddy_tls_verified", "wss_upgrade_and_real_peer_pairing_verified", "coturn_tls_and_allocate_verified")):
                    raise CertificateRotationError("real_service_tls_probe_incomplete")
                hashes = {"https": value.get("caddy_leaf_hash"), "wss": value.get("wss_leaf_hash"),
                          "viewer": value.get("viewer_wss_leaf_hash"), "turn": value.get("turn_leaf_hash")}
                if any(not isinstance(item, str) or len(item) != 64 for item in hashes.values()):
                    raise CertificateRotationError("peer_certificate_fingerprint_invalid")
                if len(set(hashes.values())) != 1:
                    raise CertificateRotationError("peer_service_certificate_mismatch")
                return hashes
    
            def validate_stage(stage: str, cert: Path, previous: str | None) -> tuple[dict[str, str], dict[str, str]]:
                before = _snapshot(docker, project, env_file, files["compose"], docker_env)
                hashes = run_probe()
                expected = _fingerprint_file(cert)
                if any(value != expected for value in hashes.values()):
                    raise CertificateRotationError("live_certificate_fingerprint_mismatch")
                after = _snapshot(docker, project, env_file, files["compose"], docker_env)
                if set(after) != {"signaling", "caddy", "coturn", "probe"} or any(item["state"] != "running" for item in after.values()):
                    raise CertificateRotationError("internal_services_not_running")
                identity = {name: item["id"] for name, item in after.items()}
                if before.get("signaling", {}).get("id") != identity["signaling"]:
                    raise CertificateRotationError("signaling_container_changed_during_tls_rotation")
                if previous is not None and hashes["https"] == previous:
                    raise CertificateRotationError("live_certificate_identity_did_not_change")
                return ({"check": f"{stage}_real_signaling_wss_coturn_tls_allocate", "status": "pass",
                         "chain_san_time_validated": True, "signaling_invite_two_peer_101_validated": True,
                         "coturn_allocate_message_integrity_validated": True, "all_live_leaf_fingerprints_match_staged_certificate": True}, identity)
    
            first, first_ids = validate_stage("old_certificate", old_leaf["cert"], None)
            checks.append(first)
            _install_leaf(files, new_leaf)
            new_ready = _preflight_for_files(env_file, cert_files)
            new_rows = {row["check"]: row for row in new_ready["checks"]}
            if any(new_rows[name]["status"] != "pass" or new_rows[name]["reason"] != "certificate_valid"
                   for name in ("https_certificate", "turn_certificate")):
                raise CertificateRotationError("new_leaf_preflight_failed")
            previous_hash = _fingerprint_file(old_leaf["cert"])
            if not _service_restart(docker, project, env_file, files["compose"], docker_env):
                # Recreate the real service pair below and verify per-service identities.
                raise CertificateRotationError("tls_services_recreate_failed")
            second, second_ids = validate_stage("renewed_certificate", new_leaf["cert"], previous_hash)
            if second_ids["caddy"] == first_ids["caddy"] or second_ids["coturn"] == first_ids["coturn"]:
                raise CertificateRotationError("tls_services_not_recreated")
            checks.extend([second, {"check": "new_certificate_leaf_changed_and_tls_services_recreated", "status": "pass",
                                   "caddy_recreated": True, "coturn_recreated": True, "signaling_container_not_recreated": True}])
    
            _install_leaf(files, old_leaf)
            rollback_ready = _preflight_for_files(env_file, cert_files)
            rollback_rows = {row["check"]: row for row in rollback_ready["checks"]}
            if rollback_ready["ready"] or any(rollback_rows[name]["reason"] != "certificate_expires_soon"
                                                for name in ("https_certificate", "turn_certificate")):
                raise CertificateRotationError("rollback_expiry_warning_missing")
            if not _service_restart(docker, project, env_file, files["compose"], docker_env):
                raise CertificateRotationError("tls_rollback_recreate_failed")
            rollback, rollback_ids = validate_stage("rollback_certificate", old_leaf["cert"], new_fingerprint)
            if rollback["status"] != "pass" or rollback_ids["caddy"] == second_ids["caddy"] or rollback_ids["coturn"] == second_ids["coturn"]:
                raise CertificateRotationError("tls_rollback_not_confirmed")
            checks.extend([rollback, {"check": "rollback_restored_original_certificate_identity", "status": "pass",
                                     "caddy_recreated": True, "coturn_recreated": True,
                                     "live_leaf_hash_restored": True}])
        except CertificateRotationError as error:
            checks.append({"check": "local_certificate_rotation", "status": "fail", "reason": str(error)})
        except (OSError, ValueError, KeyError, TypeError, IndexError, ssl.SSLError, subprocess.TimeoutExpired):
            checks.append({"check": "local_certificate_rotation", "status": "fail", "reason": "local_certificate_rotation_failed"})
        finally:
            cleanup_ok = _cleanup_project(
                docker, project, env_file, files["compose"], docker_env, attempted_start=started
            )
    return {"scope": SCOPE, "ready": bool(checks) and all(row["status"] == "pass" for row in checks) and cleanup_ok,
                "signaling_binary_sha256": hashlib.sha256(signal_binary.read_bytes()).hexdigest(),
                "runner_sha256": hashlib.sha256(Path(__file__).read_bytes()).hexdigest(),
                "executed_at_utc": dt.datetime.now(dt.timezone.utc).isoformat(timespec="seconds"),
                "network_scope": "internal_only_no_published_ports", "test_services": ["real_screenbridge_signaling", "caddy_2.10", "coturn_4.6.3"],
                "certificate_artifacts": "temporary_ca_signed_two_day_and_sixty_day_leaf_pair", "expiry_warning_and_future_expiry_preflight": "tested_against_same_leaf_files",
                "public_dns_acme_external_clients_and_alert_delivery": "not_checked", "cleanup": "completed" if cleanup_ok else "not_confirmed",
                "checks": checks}


def main() -> int:
    parser = argparse.ArgumentParser(description="隔离本地真实 Caddy/coturn/signaling TLS 证书续期与回滚检查")
    parser.add_argument("--signal-binary", type=Path, default=ROOT / "target/connectivity-smoke/release/screenbridge-signal")
    args = parser.parse_args()
    try:
        result = run_rotation(args.signal_binary)
    except CertificateRotationError as error:
        result = {"scope": SCOPE, "ready": False, "public_dns_acme_external_clients_and_alert_delivery": "not_checked", "reason": str(error)}
    print(json.dumps(result, ensure_ascii=False, indent=2))
    return 0 if result.get("ready") else 1


if __name__ == "__main__" and len(sys.argv) > 1 and sys.argv[1] == "_probe":
    sys.exit(_probe_cli())
elif __name__ == "__main__":
    sys.exit(main())
