import base64
import json
import struct
import unittest
from unittest.mock import patch

import turn_rotation as turn
import turn_rotation_signaling as real


def credential(expiry=1600, opaque_id="a" * 32):
    return {"urls": ["turn:coturn:3478?transport=udp"], "username": str(expiry) + ":" + opaque_id,
            "credential": base64.b64encode(b"a" * 20).decode(), "expires_at_unix": expiry}


def issued_credential(expiry=1600, opaque_id="a" * 32):
    return {"username": str(expiry) + ":" + opaque_id,
            "password": base64.b64encode(b"a" * 20).decode(), "expires_at": expiry}


class BytesSocket:
    def __init__(self, data): self.data = data
    def recv(self, size):
        result, self.data = self.data[:size], self.data[size:]
        return result


class RealSignalingRotationTests(unittest.TestCase):
    def test_credential_requires_real_default_lifetime_shape_and_expected_service_url(self):
        result = real.validate_credential(credential(), 1000)
        self.assertEqual(result["expires_at"], 1600)
        self.assertEqual(set(result), {"username", "password", "expires_at"})
        mutations = [
            {"expires_at_unix": 1008}, {"expires_at_unix": 1700}, {"urls": ["turn:other:3478"]},
            {"credential": "not-base64"}, {"username": "wrong-expiry:opaque"}, {"expires_at_unix": True},
            {"username": "1600:" + "g" * 32}, {"username": "1600:" + "a" * 31},
        ]
        for mutation in mutations:
            with self.subTest(mutation=mutation), self.assertRaises(turn.ProbeError):
                real.validate_credential({**credential(), **mutation}, 1000)

    def test_pairing_accepts_independent_opaque_credentials_for_each_role(self):
        class Peer:
            def __init__(self, value): self.value, self.closed = value, False
            def receive_json(self): return self.value
            def close(self): self.closed = True
        host_turn, viewer_turn = credential(opaque_id="a" * 32), credential(opaque_id="b" * 32)
        host, viewer = Peer({"type": "peer_ready", "turn": host_turn}), Peer({"type": "peer_ready", "turn": viewer_turn})
        with patch.object(real, "_http_json", side_effect=[(201, {"code": "b" * 32}), (200, credential())]), \
             patch.object(real.SignalingSocket, "open", side_effect=[host, viewer]) as opened, \
             patch.object(real.time, "time", return_value=1000):
            result = real.issue_real_credential()
        self.assertEqual(result["host"]["username"], host_turn["username"])
        self.assertEqual(result["viewer"]["username"], viewer_turn["username"])
        self.assertEqual([call.args[2] for call in opened.call_args_list], ["host", "viewer"])
        self.assertTrue(host.closed and viewer.closed)

    def test_pairing_rejects_unpaired_peer_and_closes_sockets(self):
        class Peer:
            def __init__(self, value): self.value, self.closed = value, False
            def receive_json(self): return self.value
            def close(self): self.closed = True
        host = Peer({"type": "peer_ready", "turn": credential()})
        viewer = Peer({"type": "error", "reason": "sensitive server text"})
        with patch.object(real, "_http_json", return_value=(201, {"code": "b" * 32})), \
             patch.object(real.SignalingSocket, "open", side_effect=[host, viewer]), \
             self.assertRaisesRegex(turn.ProbeError, "real_signal_pairing_invalid"):
            real.issue_real_credential()
        self.assertTrue(host.closed and viewer.closed)

    def test_websocket_reader_rejects_masked_fragmented_or_large_frames(self):
        for data in [b"\x01\x00", b"\x81\x80", b"\x81\x7e" + struct.pack("!H", 9000), b"\x88\x00"]:
            with self.subTest(data=data), self.assertRaises(turn.ProbeError):
                real.SignalingSocket(BytesSocket(data), b"").receive_json()
        payload = json.dumps({"type": "peer_ready", "turn": None}).encode()
        result = real.SignalingSocket(BytesSocket(bytes((0x81, len(payload))) + payload), b"").receive_json()
        self.assertEqual(result["type"], "peer_ready")

    def test_issue_output_allowlist_rejects_extra_fields_and_private_errors(self):
        payload = {"host": issued_credential(), "viewer": issued_credential(opaque_id="b" * 32), "extra": "leak"}
        result = type("Result", (), {"returncode": 0, "stdout": json.dumps(payload).encode()})()
        with patch.object(turn, "_docker", return_value=result), self.assertRaisesRegex(turn.ProbeError, "real_signal_issue_probe_failed"):
            real._issue("container", {})

    def test_issue_accepts_only_distinct_sanitized_peer_credentials(self):
        payload = {"host": issued_credential(), "viewer": issued_credential(opaque_id="b" * 32)}
        result = type("Result", (), {"returncode": 0, "stdout": json.dumps(payload).encode()})()
        with patch.object(turn, "_docker", return_value=result), patch.object(real.time, "time", return_value=1000):
            self.assertEqual(real._issue("container", {}), payload)
        payload["viewer"] = issued_credential()
        result.stdout = json.dumps(payload).encode()
        with patch.object(turn, "_docker", return_value=result), self.assertRaisesRegex(turn.ProbeError, "real_signal_issue_probe_failed"):
            real._issue("container", {})


if __name__ == "__main__":
    unittest.main()
