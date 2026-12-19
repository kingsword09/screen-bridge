from __future__ import annotations

import datetime as dt
import base64
import hashlib
import json
import os
import secrets
import socket
import ssl
import struct
import subprocess
import sys
import tempfile
import threading
import unittest
from pathlib import Path
from unittest import mock

import preflight


SECRET = "0123456789abcdef0123456789abcdef"
COMPOSE = """services:
  signaling:
    environment:
      SCREENBRIDGE_TURN_URLS: ${SCREENBRIDGE_TURN_URLS:?required}
      SCREENBRIDGE_TURN_SHARED_SECRET: ${TURN_SHARED_SECRET:?required}
  caddy:
    environment:
      SCREENBRIDGE_SIGNAL_DOMAIN: ${SCREENBRIDGE_SIGNAL_DOMAIN:?required}
    ports:
      - "80:80/tcp"
      - "443:443/tcp"
  coturn:
    network_mode: host
    command:
      - --realm=${TURN_REALM:?required}
      - --static-auth-secret=${TURN_SHARED_SECRET:?required}
      - --external-ip=${TURN_EXTERNAL_IP:?required}
      - --listening-port=3478
      - --tls-listening-port=5349
      - --min-port=49160
      - --max-port=49200
"""


class ProductionPreflightTest(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.env_path = self.root / ".env"
        self.compose_path = self.root / "compose.yml"
        self.https_cert = self.root / "https.pem"
        self.turn_cert = self.root / "turn.pem"
        self.turn_key = self.root / "turn.key"
        self.docker = self.root / "docker"
        self.compose_path.write_text(COMPOSE, encoding="utf-8")
        self.docker.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
        self.docker.chmod(0o755)
        self._make_certificate(self.https_cert, "signal.preflight-sample.net")
        self._make_certificate(self.turn_cert, "turn.preflight-sample.net", self.turn_key)
        self.write_env()

    def tearDown(self) -> None:
        self.temp.cleanup()

    def _make_certificate(self, cert: Path, dns_name: str, key: Path | None = None, days: int = 60) -> Path:
        key = key or self.root / f"{cert.stem}.key"
        config = self.root / f"{cert.stem}.cnf"
        config.write_text(
            "\n".join(
                (
                    "[req]",
                    "distinguished_name = dn",
                    "x509_extensions = ext",
                    "prompt = no",
                    "[dn]",
                    "CN = " + dns_name,
                    "[ext]",
                    "subjectAltName = @names",
                    "[names]",
                    "DNS.1 = " + dns_name,
                    "",
                )
            ),
            encoding="utf-8",
        )
        result = subprocess.run(
            [
                "openssl",
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-keyout",
                str(key),
                "-out",
                str(cert),
                "-days",
                str(days),
                "-config",
                str(config),
            ],
            check=False,
            capture_output=True,
        )
        self.assertEqual(0, result.returncode, "test certificate generation failed")
        return key

    def write_env(self, overrides: dict[str, str] | None = None) -> None:
        values = {
            "SCREENBRIDGE_SIGNAL_DOMAIN": "signal.preflight-sample.net",
            "SCREENBRIDGE_SIGNAL_URL": "wss://signal.preflight-sample.net",
            "TURN_REALM": "turn.preflight-sample.net",
            "TURN_EXTERNAL_IP": "8.8.8.8",
            "TURN_SHARED_SECRET": SECRET,
            "SCREENBRIDGE_TURN_URLS": (
                "stun:turn.preflight-sample.net:3478,"
                "turn:turn.preflight-sample.net:3478?transport=udp,"
                "turns:turn.preflight-sample.net:5349?transport=tcp"
            ),
        }
        values.update(overrides or {})
        self.env_path.write_text("\n".join(f"{key}={value}" for key, value in values.items()) + "\n", encoding="utf-8")

    def run_checks(self, cert_min_valid_days: int = 14) -> dict:
        return preflight.run_preflight(
            self.env_path,
            self.compose_path,
            self.https_cert,
            self.turn_cert,
            self.turn_key,
            docker_bin=str(self.docker),
            cert_min_valid_days=cert_min_valid_days,
        )

    def statuses(self, result: dict) -> dict[str, str]:
        return {item["check"]: item["status"] for item in result["checks"]}

    def test_valid_sample_passes_without_printing_secret(self) -> None:
        result = self.run_checks()
        self.assertTrue(result["ready"])
        self.assertEqual("not_checked", result["external_dns_https_wss_turn_ice_session"])
        threshold = next(item for item in result["checks"] if item["check"] == "certificate_validity_window")
        self.assertEqual("pass", threshold["status"])
        self.assertEqual("minimum_remaining_days_parameter_only", threshold["scope"])
        self.assertIn("不表示任何实际证书文件已检查或通过", threshold["message"])
        rendered = json.dumps(result)
        self.assertNotIn(SECRET, rendered)
        self.assertNotIn("8.8.8.8", rendered)

    def test_valid_threshold_does_not_claim_missing_certificates_are_valid(self) -> None:
        missing_turn_cert = self.root / "not-provided-turn.pem"
        result = preflight.run_preflight(
            self.env_path,
            self.compose_path,
            None,
            missing_turn_cert,
            self.root / "not-provided-turn.key",
            docker_bin=str(self.docker),
        )
        checks = {item["check"]: item for item in result["checks"]}
        self.assertFalse(result["ready"])
        self.assertEqual("pass", checks["certificate_validity_window"]["status"])
        self.assertEqual("minimum_remaining_days_parameter_only", checks["certificate_validity_window"]["scope"])
        self.assertEqual("https_certificate_path_not_supplied", checks["https_certificate"]["reason"])
        self.assertEqual("certificate_missing", checks["turn_certificate"]["reason"])

    def test_missing_values_and_invalid_dns_url_ip_and_secret_are_reported_by_name(self) -> None:
        self.write_env(
            {
                "SCREENBRIDGE_SIGNAL_DOMAIN": "",
                "SCREENBRIDGE_SIGNAL_URL": "https://other.example.com",
                "TURN_REALM": "turn.preflight-sample.net",
                "TURN_EXTERNAL_IP": "192.168.1.4",
                "TURN_SHARED_SECRET": "replace-this-secret",
                "SCREENBRIDGE_TURN_URLS": "turn:other.example.com:3478?transport=udp",
            }
        )
        result = self.run_checks()
        statuses = self.statuses(result)
        self.assertFalse(result["ready"])
        for check in ("required_values", "signal_dns_name", "signal_url", "turn_urls", "turn_public_ipv4", "turn_shared_secret"):
            self.assertEqual("fail", statuses[check], check)
        rendered = json.dumps(result)
        self.assertNotIn("replace-this-secret", rendered)
        self.assertNotIn("192.168.1.4", rendered)

    def test_expired_or_mismatched_certificate_fails_without_emitting_pem_data(self) -> None:
        real_datetime = dt.datetime

        class FutureDateTime(real_datetime):
            @classmethod
            def now(cls, tz=None):
                return real_datetime.now(tz) + dt.timedelta(days=64)

        with mock.patch.object(preflight.dt, "datetime", FutureDateTime):
            result = self.run_checks()
        statuses = self.statuses(result)
        self.assertEqual("fail", statuses["https_certificate"])
        self.assertEqual("fail", statuses["turn_certificate"])
        self.assertEqual("certificate_expired", next(x["reason"] for x in result["checks"] if x["check"] == "turn_certificate"))
        self.assertNotIn("BEGIN CERTIFICATE", json.dumps(result))

        result = preflight.run_preflight(
            self.env_path,
            self.compose_path,
            self.turn_cert,
            self.turn_cert,
            self.turn_key,
            docker_bin=str(self.docker),
        )
        self.assertEqual("fail", self.statuses(result)["https_certificate"])
        self.assertEqual("certificate_dns_name_mismatch", next(x["reason"] for x in result["checks"] if x["check"] == "https_certificate"))

    def test_private_key_mismatch_compose_failure_and_missing_ports_fail_closed(self) -> None:
        other_key = self.root / "other.key"
        self._make_certificate(self.root / "other.pem", "other.preflight-sample.net", other_key)
        self.turn_key.write_bytes(other_key.read_bytes())
        self.docker.write_text("#!/bin/sh\nexit 1\n", encoding="utf-8")
        self.compose_path.write_text(COMPOSE.replace("--max-port=49200", "--max-port=49201"), encoding="utf-8")
        result = self.run_checks()
        statuses = self.statuses(result)
        self.assertEqual("fail", statuses["turn_private_key"])
        self.assertEqual("fail", statuses["compose_interpolation"])
        self.assertEqual("fail", statuses["required_ports"])

        self.compose_path.write_text(
            COMPOSE.replace('"443:443/tcp"', '"443:443/udp"').replace("--min-port=49160", "--min-port=49161"),
            encoding="utf-8",
        )
        result = self.run_checks()
        self.assertEqual("fail", self.statuses(result)["required_ports"])

    def test_missing_compose_variable_is_detected_before_invoking_compose(self) -> None:
        self.write_env({"TURN_SHARED_SECRET": ""})
        result = self.run_checks()
        statuses = self.statuses(result)
        self.assertEqual("fail", statuses["required_values"])
        self.assertEqual("fail", statuses["compose_interpolation"])
        self.assertEqual(
            "compose_variable_missing",
            next(x["reason"] for x in result["checks"] if x["check"] == "compose_interpolation"),
        )

    def test_expiry_window_warns_and_fails_readiness_for_each_service_without_values(self) -> None:
        self._make_certificate(self.https_cert, "signal.preflight-sample.net", days=2)
        result = self.run_checks()
        checks = {item["check"]: item for item in result["checks"]}
        self.assertFalse(result["ready"])
        self.assertEqual("certificate_expires_soon", checks["https_certificate"]["reason"])
        self.assertEqual("warning", checks["https_certificate"]["severity"])
        self.assertIn("HTTPS/signaling 证书", checks["https_certificate"]["message"])
        self.assertIn("14 天检查窗口", checks["https_certificate"]["message"])
        self.assertEqual("pass", checks["turn_certificate"]["status"])

        self._make_certificate(self.https_cert, "signal.preflight-sample.net")
        self._make_certificate(self.turn_cert, "turn.preflight-sample.net", self.turn_key, days=2)
        result = self.run_checks()
        checks = {item["check"]: item for item in result["checks"]}
        self.assertEqual("pass", checks["https_certificate"]["status"])
        self.assertEqual("certificate_expires_soon", checks["turn_certificate"]["reason"])
        self.assertIn("TURN TLS 证书", checks["turn_certificate"]["message"])
        self.assertTrue(self.run_checks(cert_min_valid_days=1)["ready"])
        rendered = json.dumps(result, ensure_ascii=False)
        for private_value in (SECRET, "signal.preflight-sample.net", "turn.preflight-sample.net", "BEGIN CERTIFICATE", "PRIVATE KEY"):
            self.assertNotIn(private_value, rendered)

    def test_invalid_validity_window_fails_without_checking_certificates(self) -> None:
        for days in (0, -1, 3651, True, 14.0):
            with self.subTest(days=days):
                with mock.patch("preflight._check_certificate") as check_cert:
                    result = self.run_checks(cert_min_valid_days=days)
                self.assertFalse(result["ready"])
                check_cert.assert_not_called()
                self.assertEqual("certificate_window_invalid", next(item["reason"] for item in result["checks"] if item["check"] == "certificate_validity_window"))

    def test_cli_expiry_window_and_readiness_exit_codes_are_sanitized(self) -> None:
        self._make_certificate(self.https_cert, "signal.preflight-sample.net", days=2)
        command = [
            sys.executable, str(Path(preflight.__file__).resolve()),
            "--env-file", str(self.env_path), "--compose-file", str(self.compose_path),
            "--https-cert", str(self.https_cert), "--turn-cert", str(self.turn_cert),
            "--turn-key", str(self.turn_key),
        ]
        environment = {**os.environ, "PATH": str(self.root) + os.pathsep + os.environ.get("PATH", "")}
        for arguments, exit_code, reason in (
            ([], 1, "certificate_expires_soon"),
            (["--cert-min-valid-days", "1"], 0, "certificate_valid"),
            (["--cert-min-valid-days", "0"], 1, "certificate_window_invalid"),
        ):
            with self.subTest(arguments=arguments):
                completed = subprocess.run(command + arguments, capture_output=True, text=True, env=environment)
                self.assertEqual(exit_code, completed.returncode)
                self.assertEqual("", completed.stderr)
                result = json.loads(completed.stdout)
                self.assertEqual(exit_code == 0, result["ready"])
                self.assertEqual(reason, next(item["reason"] for item in result["checks"] if item["check"] == "https_certificate"))
                for value in (SECRET, "signal.preflight-sample.net", "turn.preflight-sample.net", "8.8.8.8", str(self.root), "BEGIN CERTIFICATE", "PRIVATE KEY"):
                    self.assertNotIn(value, completed.stdout)

    def test_self_signed_wss_and_turn_tls_fixtures_validate_before_renewal_and_after_rollback(self) -> None:
        old_cert, new_cert = self.root / "local-old.pem", self.root / "local-new.pem"
        old_key = self._make_certificate(old_cert, "localhost", days=2)
        new_key = self._make_certificate(new_cert, "localhost", days=60)
        trust = self.root / "local-trust.pem"
        trust.write_bytes(old_cert.read_bytes() + new_cert.read_bytes())
        client_tls = ssl.create_default_context(cafile=str(trust))
        for protocol in ("wss", "turn_tls"):
            with self.subTest(protocol=protocol):
                with LocalTLSFixture(old_cert, old_key, protocol) as endpoint:
                    before = endpoint.probe(client_tls)
                    endpoint.reload(new_cert, new_key)
                    after = endpoint.probe(client_tls)
                    endpoint.reload(old_cert, old_key)
                    rollback = endpoint.probe(client_tls)
                self.assertNotEqual(before, after)
                self.assertEqual(before, rollback)
        self.assertEqual((False, "certificate_expires_soon"), preflight._check_certificate(old_cert, "localhost"))
        self.assertEqual((True, "certificate_valid"), preflight._check_certificate(new_cert, "localhost"))


class LocalTLSFixture:
    """Loopback protocol stub: certificate/TLS evidence only, not Caddy or coturn acceptance."""

    def __init__(self, cert: Path, key: Path, protocol: str):
        self.protocol = protocol
        self.listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.listener.bind(("127.0.0.1", 0))
        self.listener.listen()
        self.listener.settimeout(0.1)
        self.port = self.listener.getsockname()[1]
        self.stopped = threading.Event()
        self.failure: Exception | None = None
        self.reload(cert, key)
        self.thread = threading.Thread(target=self._serve, daemon=True)

    def reload(self, cert: Path, key: Path) -> None:
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(certfile=cert, keyfile=key)
        self.context = context

    def __enter__(self):
        self.thread.start()
        return self

    def __exit__(self, *_args):
        self.stopped.set()
        self.thread.join(timeout=3)
        self.listener.close()
        if self.thread.is_alive():
            raise AssertionError("local TLS fixture thread did not stop")
        if self.failure:
            raise AssertionError("local TLS fixture failed") from self.failure

    @staticmethod
    def _exact(connection: socket.socket, count: int) -> bytes:
        data = bytearray()
        while len(data) < count:
            chunk = connection.recv(count - len(data))
            if not chunk:
                raise ValueError("local TLS fixture closed unexpectedly")
            data.extend(chunk)
        return bytes(data)

    @staticmethod
    def _headers(connection: socket.socket) -> bytes:
        data = bytearray()
        while b"\r\n\r\n" not in data:
            chunk = connection.recv(1024)
            if not chunk:
                raise ValueError("local WSS fixture closed before headers completed")
            data.extend(chunk)
            if len(data) > 8192:
                raise ValueError("local WSS fixture headers exceed test bound")
        return bytes(data)

    def _serve(self) -> None:
        try:
            while not self.stopped.is_set():
                try:
                    raw, _ = self.listener.accept()
                except TimeoutError:
                    continue
                raw.settimeout(2)
                with raw, self.context.wrap_socket(raw, server_side=True) as connection:
                    if self.protocol == "wss":
                        request = self._headers(connection)
                        key = next(line.split(":", 1)[1].strip() for line in request.decode("ascii").split("\r\n") if line.lower().startswith("sec-websocket-key:"))
                        accept = base64.b64encode(hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode("ascii")).digest()).decode("ascii")
                        connection.sendall(("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n" + f"Sec-WebSocket-Accept: {accept}\r\n\r\n").encode("ascii"))
                    else:
                        request = self._exact(connection, 20)
                        kind, length, cookie, transaction = struct.unpack("!HHI12s", request)
                        if (kind, length, cookie) != (1, 0, 0x2112A442):
                            raise ValueError("invalid test STUN request")
                        connection.sendall(struct.pack("!HHI12s", 0x0101, 0, cookie, transaction))
        except Exception as error:
            self.failure = error

    def probe(self, context: ssl.SSLContext) -> str:
        with socket.create_connection(("127.0.0.1", self.port), timeout=2) as raw:
            with context.wrap_socket(raw, server_hostname="localhost") as connection:
                fingerprint = hashlib.sha256(connection.getpeercert(binary_form=True)).hexdigest()
                if self.protocol == "wss":
                    key = base64.b64encode(secrets.token_bytes(16)).decode("ascii")
                    expected = base64.b64encode(hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode("ascii")).digest()).decode("ascii")
                    connection.sendall(("GET /fixture HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n" + f"Sec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n").encode("ascii"))
                    response = self._headers(connection)
                    if not response.startswith(b"HTTP/1.1 101 ") or f"Sec-WebSocket-Accept: {expected}".encode("ascii") not in response:
                        raise AssertionError("local WSS TLS fixture upgrade failed")
                else:
                    transaction = secrets.token_bytes(12)
                    connection.sendall(struct.pack("!HHI12s", 1, 0, 0x2112A442, transaction))
                    reply = self._exact(connection, 20)
                    if struct.unpack("!HHI12s", reply) != (0x0101, 0, 0x2112A442, transaction):
                        raise AssertionError("local STUN over TLS fixture failed")
                return fingerprint


if __name__ == "__main__":
    unittest.main()
