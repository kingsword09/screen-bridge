from __future__ import annotations

import unittest

import probe_rfb_security_types as probe


class MemoryStream:
    def __init__(self, incoming: bytes):
        self.incoming = bytearray(incoming)
        self.sent = bytearray()
        self.closed = False
        self.timeout = None

    def settimeout(self, value: float) -> None:
        self.timeout = value

    def recv(self, size: int) -> bytes:
        data = bytes(self.incoming[:size])
        del self.incoming[:size]
        return data

    def sendall(self, data: bytes) -> None:
        self.sent.extend(data)

    def close(self) -> None:
        self.closed = True


class RfbSecurityProbeTests(unittest.TestCase):
    def run_probe(self, server_bytes: bytes, **kwargs):
        stream = MemoryStream(server_bytes)
        captured = {}

        def connector(address, timeout):
            captured["address"] = address
            captured["timeout"] = timeout
            return stream

        result = probe.probe(
            kwargs.pop("host", "mac.example.test"),
            kwargs.pop("port", 5900),
            kwargs.pop("target_id", "controlled-mac"),
            kwargs.pop("timeout_seconds", 2.0),
            connector=connector,
        )
        self.assertEqual(kwargs, {})
        return result, stream, captured

    def test_reads_offered_apple_security_type_ids_without_selecting_one(self) -> None:
        greeting = b"RFB 003.889\n"
        result, stream, captured = self.run_probe(greeting + bytes((4, 30, 33, 36, 35)))
        self.assertEqual(result["server_banner"], "RFB 003.889\n")
        self.assertEqual(result["client_banner_sent"], "RFB 003.008\n")
        self.assertEqual(result["advertised_security_types"], [30, 33, 36, 35])
        self.assertEqual(result["result"], "security_types_observed")
        self.assertFalse(result["scope"]["security_type_selected"])
        self.assertFalse(result["scope"]["credentials_sent"])
        self.assertEqual(bytes(stream.sent), b"RFB 003.008\n")
        self.assertEqual(captured, {"address": ("mac.example.test", 5900), "timeout": 2.0})
        self.assertTrue(stream.closed)

    def test_rfb_3_3_records_server_selected_type_without_client_selection(self) -> None:
        result, stream, _ = self.run_probe(b"RFB 003.003\n" + (2).to_bytes(4, "big"))
        self.assertEqual(result["client_banner_sent"], "RFB 003.003\n")
        self.assertEqual(result["response_kind"], "server_selected_type_for_rfb_3_3")
        self.assertEqual(result["server_selected_security_type"], 2)
        self.assertEqual(bytes(stream.sent), b"RFB 003.003\n")
        self.assertFalse(result["scope"]["security_type_selected"])

    def test_zero_security_types_does_not_read_or_report_server_reason_text(self) -> None:
        reason = b"private server-side text"
        result, stream, _ = self.run_probe(
            b"RFB 003.008\n\x00" + len(reason).to_bytes(4, "big") + reason
        )
        self.assertEqual(result["response_kind"], "server_offered_no_security_types")
        self.assertNotIn("private server-side text", repr(result))
        self.assertEqual(bytes(stream.incoming), len(reason).to_bytes(4, "big") + reason)
        self.assertEqual(bytes(stream.sent), b"RFB 003.008\n")

    def test_unsupported_or_malformed_banner_fails_before_sending_version(self) -> None:
        for greeting, code in [
            (b"not an RFB greeting", "rfb_banner_invalid"),
            (b"RFB 004.008\n", "rfb_version_unsupported"),
            (b"RFB 003.002\n", "rfb_version_unsupported"),
        ]:
            stream = MemoryStream(greeting)
            with self.assertRaisesRegex(probe.ProbeError, code):
                probe.probe("192.0.2.8", 5900, "fixture", connector=lambda *_args, **_kwargs: stream)
            self.assertEqual(bytes(stream.sent), b"")
            self.assertTrue(stream.closed)

    def test_truncated_security_list_is_reported_and_socket_is_closed(self) -> None:
        stream = MemoryStream(b"RFB 003.008\n\x03\x1e")
        with self.assertRaisesRegex(probe.ProbeError, "response_truncated"):
            probe.probe("192.0.2.8", 5900, "fixture", connector=lambda *_args, **_kwargs: stream)
        self.assertEqual(bytes(stream.sent), b"RFB 003.008\n")
        self.assertTrue(stream.closed)

    def test_rejects_url_credentials_paths_invalid_ids_ports_and_timeouts(self) -> None:
        for host in (
            "vnc://alice:secret@mac:5900", "user@mac", "mac/path", "mac?secret",
            "[2001:db8::1]", "fe80::1%en0", "-bad.example", "mac.example\n",
        ):
            with self.assertRaisesRegex(probe.ProbeError, "target_host_invalid"):
                probe.probe(host, 5900, "fixture", connector=lambda *_args, **_kwargs: self.fail("must not connect"))
        for args, code in [
            (("mac.example.test", 0, "fixture"), "target_port_invalid"),
            (("mac.example.test", 5900, "contains spaces"), "target_id_invalid"),
            (("mac.example.test", 5900, "fixture", 10.0), "timeout_out_of_range"),
        ]:
            with self.assertRaisesRegex(probe.ProbeError, code):
                probe.probe(*args, connector=lambda *_args, **_kwargs: self.fail("must not connect"))


if __name__ == "__main__":
    unittest.main()
