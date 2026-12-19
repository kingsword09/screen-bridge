from __future__ import annotations

import json
import struct
import unittest
from unittest import mock

import probes


class Response:
    def __init__(self, status: int, body: bytes):
        self.status = status
        self.body = body

    def __enter__(self):
        return self

    def __exit__(self, *_args):
        return False

    def read(self, _limit: int) -> bytes:
        return self.body


class FakeDatagramSocket:
    def __init__(self, response: bytes | None = None, error: Exception | None = None):
        self.response = response
        self.error = error

    def __enter__(self):
        return self

    def __exit__(self, *_args):
        return False

    def settimeout(self, _timeout):
        pass

    def sendto(self, _request, _address):
        pass

    def recvfrom(self, _size):
        if self.error:
            raise self.error
        return self.response, ("127.0.0.1", 3478)


class ServiceProbeTests(unittest.TestCase):
    def test_signaling_health_is_checked_independently_and_has_chinese_failure_messages(self):
        with mock.patch("probes.urllib.request.urlopen", return_value=Response(200, b'{"status":"ok"}')):
            result = probes.probe_signaling_health("http://127.0.0.1:8787/healthz")
        self.assertEqual("pass", result["status"])
        self.assertEqual("health_ok", result["reason"])

        with mock.patch("probes.urllib.request.urlopen", side_effect=OSError("private socket detail")):
            result = probes.probe_signaling_health("http://127.0.0.1:8787/healthz")
        self.assertEqual("fail", result["status"])
        self.assertIn("检查服务进程", result["message"])
        self.assertNotIn("private socket detail", json.dumps(result, ensure_ascii=False))

        with mock.patch("probes.urllib.request.urlopen", return_value=Response(200, b'{"status":"starting"}')):
            result = probes.probe_signaling_health("http://127.0.0.1:8787/healthz")
        self.assertEqual("health_body_invalid", result["reason"])
        self.assertIn("不是预期的健康响应", result["message"])

    def test_caddy_probe_requires_wss_and_reports_tls_upgrade_separately(self):
        result = probes.probe_caddy_wss("https://localhost")
        self.assertEqual("wss_origin_invalid", result["reason"])
        self.assertIn("应使用 wss://", result["message"])

        with (
            mock.patch("probes._new_local_invite", return_value="one-time-local-probe-code"),
            mock.patch("probes._websocket_upgrade", return_value=True),
        ):
            result = probes.probe_caddy_wss("wss://localhost:8443")
        self.assertEqual("pass", result["status"])
        self.assertIn("不代表公网或 ICE 会话通过", result["message"])
        self.assertNotIn("one-time-local-probe-code", json.dumps(result, ensure_ascii=False))

        with (
            mock.patch("probes._new_local_invite", return_value="one-time-local-probe-code"),
            mock.patch("probes._websocket_upgrade", return_value=False),
        ):
            result = probes.probe_caddy_wss("wss://localhost:8443")
        self.assertEqual("wss_upgrade_rejected", result["reason"])
        self.assertIn("101 握手", result["message"])

    def test_coturn_readiness_validates_stun_transaction_and_keeps_relay_unchecked(self):
        transaction = bytes(range(12))
        response = struct.pack("!HHI12s", 0x0101, 0, probes._STUN_MAGIC_COOKIE, transaction)
        fake_socket = FakeDatagramSocket(response)
        with (
            mock.patch("probes.secrets.token_bytes", return_value=transaction),
            mock.patch("probes.socket.socket", return_value=fake_socket),
        ):
            result = probes.probe_coturn_stun("127.0.0.1", 13478)
        self.assertEqual("pass", result["status"])
        self.assertIn("未执行 TURN allocation", result["message"])

        fake_socket = FakeDatagramSocket(error=TimeoutError("private timeout detail"))
        with (
            mock.patch("probes.secrets.token_bytes", return_value=transaction),
            mock.patch("probes.socket.socket", return_value=fake_socket),
        ):
            result = probes.probe_coturn_stun("127.0.0.1", 13478)
        self.assertEqual("stun_no_response", result["reason"])
        self.assertIn("UDP STUN readiness", result["message"])
        self.assertNotIn("private timeout detail", json.dumps(result, ensure_ascii=False))

    def test_combined_result_does_not_promote_local_readiness_to_public_session(self):
        with (
            mock.patch("probes.probe_signaling_health", return_value={"component": "signaling", "status": "pass"}),
            mock.patch("probes.probe_caddy_wss", return_value={"component": "caddy", "status": "pass"}),
            mock.patch("probes.probe_coturn_stun", return_value={"component": "coturn", "status": "pass"}),
        ):
            result = probes.run_probes("http://127.0.0.1/healthz", "wss://localhost", "127.0.0.1", 13478)
        self.assertTrue(result["ready"])
        self.assertEqual("local_service_readiness_only", result["scope"])
        self.assertEqual("not_checked", result["internet_dns_and_end_to_end_ice_turn_session"])


if __name__ == "__main__":
    unittest.main()
