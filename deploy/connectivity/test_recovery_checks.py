from __future__ import annotations

import json
import struct
import unittest
from unittest import mock

from recovery_checks import ProbeWebSocket


class SocketChunks:
    def __init__(self, chunks: list[bytes | Exception]):
        self.chunks = list(chunks)
        self.sent = bytearray()

    def recv(self, count: int) -> bytes:
        if not self.chunks:
            return b""
        item = self.chunks.pop(0)
        if isinstance(item, Exception):
            raise item
        if len(item) > count:
            self.chunks.insert(0, item[count:])
        return item[:count]

    def sendall(self, value: bytes) -> None:
        self.sent.extend(value)

    def close(self) -> None:
        pass


class RecoveryClientTests(unittest.TestCase):
    def test_json_frames_survive_partial_reads_and_automatic_ping_response(self):
        payload = b'{"type":"peer_ready"}'
        connection = SocketChunks([b"\x89", b"\x02hi\x81", bytes([len(payload)]) + payload])
        client = ProbeWebSocket(connection)
        self.assertEqual({"type": "peer_ready"}, client.receive_json())
        self.assertEqual(0x8A, connection.sent[0])
        self.assertEqual(0x82, connection.sent[1])

    def test_client_masks_synthetic_sdp_and_supports_extended_payload_length(self):
        connection = SocketChunks([])
        client = ProbeWebSocket(connection)
        payload = b"v=0\r\n" + b"x" * 256
        with mock.patch("recovery_checks.secrets.token_bytes", return_value=b"mask"):
            client.send(1, payload)
        data = connection.sent
        self.assertEqual((0x81, 0xFE), (data[0], data[1]))
        self.assertEqual(len(payload), struct.unpack("!H", data[2:4])[0])
        self.assertEqual(b"mask", data[4:8])
        decoded = bytes(byte ^ b"mask"[index % 4] for index, byte in enumerate(data[8:]))
        self.assertEqual(payload, decoded)

    def test_unexpected_mask_fragmentation_and_large_frames_are_rejected(self):
        for frame in (b"\x81\x80", b"\x01\x00", b"\x81\x7f" + struct.pack("!Q", 1_000_000)):
            with self.subTest(frame_header=frame[:2].hex()):
                with self.assertRaises(ValueError):
                    ProbeWebSocket(SocketChunks([frame])).receive()

    def test_restart_close_drains_old_written_offer_but_timeout_is_not_close_evidence(self):
        old = json.dumps({"type": "offer", "sdp": "synthetic-old-offer"}).encode()
        frame = bytes([0x81, len(old)]) + old
        self.assertTrue(ProbeWebSocket(SocketChunks([frame, b"\x88\x00"])).closed_after_restart())
        self.assertFalse(ProbeWebSocket(SocketChunks([TimeoutError()])).closed_after_restart())


if __name__ == "__main__":
    unittest.main()
