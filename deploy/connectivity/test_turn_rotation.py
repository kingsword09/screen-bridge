import base64
import hashlib
import hmac
import json
import socket
import struct
import unittest
from unittest.mock import patch
import zlib

import turn_rotation as turn


def response(kind, transaction, attrs, key=None):
    packet = turn.message(kind, transaction, attrs, key)
    prefix = packet[:2] + struct.pack("!H", len(packet) - 20 + 8) + packet[4:]
    return prefix + turn.attribute(turn.FINGERPRINT, struct.pack("!I", zlib.crc32(prefix) ^ 0x5354554E))


def error_attrs(code=401, nonce=b"nonce"):
    return (turn.attribute(turn.ERROR_CODE, b"\0\0" + bytes((code // 100, code % 100)))
            + turn.attribute(turn.REALM, b"fixture.realm") + turn.attribute(turn.NONCE, nonce))


def success_attrs():
    port = 50000 ^ (turn.MAGIC_COOKIE >> 16)
    return (turn.attribute(turn.XOR_RELAYED_ADDRESS, b"\0\x01" + struct.pack("!H", port) + b"\x01\x02\x03\x04")
            + turn.attribute(turn.LIFETIME, struct.pack("!I", 30)))


class FakeSocket:
    def __init__(self, callback):
        self.callback = callback
        self.sent = []

    def __enter__(self): return self
    def __exit__(self, *_): pass
    def settimeout(self, _): pass
    def bind(self, _): pass
    def connect(self, _): pass
    def send(self, packet): self.sent.append(packet)
    def recv(self, _): return self.callback(self.sent[-1], len(self.sent))


class TurnRotationTests(unittest.TestCase):
    def setUp(self):
        self.credential = {"username": "100000:private-suffix", "password": "private-credential"}
        self.key = hashlib.md5(b"100000:private-suffix:fixture.realm:private-credential").digest()

    def run_probe(self, callback):
        fake = FakeSocket(callback)
        with patch.object(turn.socket, "socket", return_value=fake):
            result = turn.allocation_probe("private-host", self.credential)
        return result, fake

    def test_rest_issuer_matches_production_algorithm(self):
        result = turn.rest_credentials(b"fixture-secret", 10600, "opaque-id")
        expected = base64.b64encode(hmac.digest(b"fixture-secret", b"10600:opaque-id", "sha1")).decode()
        self.assertEqual(result, {"username": "10600:opaque-id", "password": expected, "expires_at": 10600})

    def test_success_requires_challenge_and_verified_integrity(self):
        def callback(packet, count):
            tx = packet[8:20]
            return response(turn.ALLOCATE_ERROR, tx, error_attrs()) if count == 1 else response(turn.ALLOCATE_SUCCESS, tx, success_attrs(), self.key)
        result, fake = self.run_probe(callback)
        self.assertTrue(result["allocated"])
        self.assertEqual(result["response_integrity"], "verified")
        self.assertEqual(len(fake.sent), 2)
        self.assertNotIn(b"private-credential", fake.sent[-1])
        _, fields = turn.parse_message(response(turn.ALLOCATE_SUCCESS, b"a" * 12, success_attrs(), self.key), b"a" * 12)
        self.assertIn(turn.MESSAGE_INTEGRITY, [field for field, _, _ in fields])

    def test_success_without_or_with_wrong_integrity_is_rejected(self):
        for key in (None, b"wrong-key"):
            def callback(packet, count):
                tx = packet[8:20]
                return response(turn.ALLOCATE_ERROR, tx, error_attrs()) if count == 1 else response(turn.ALLOCATE_SUCCESS, tx, success_attrs(), key)
            with self.subTest(key=key), self.assertRaisesRegex(turn.ProbeError, "allocation_response_integrity_invalid"):
                self.run_probe(callback)

    def test_unprompted_success_and_bad_relay_address_are_rejected(self):
        with self.assertRaisesRegex(turn.ProbeError, "allocation_response_integrity_invalid"):
            self.run_probe(lambda packet, _: response(turn.ALLOCATE_SUCCESS, packet[8:20], success_attrs()))
        def callback(packet, count):
            tx = packet[8:20]
            attrs = turn.attribute(turn.XOR_RELAYED_ADDRESS, b"\0\x02\0\x01abcd") + turn.attribute(turn.LIFETIME, struct.pack("!I", 30))
            return response(turn.ALLOCATE_ERROR, tx, error_attrs()) if count == 1 else response(turn.ALLOCATE_SUCCESS, tx, attrs, self.key)
        with self.assertRaisesRegex(turn.ProbeError, "allocation_relay_attribute_invalid"):
            self.run_probe(callback)

    def test_auth_rejection_is_explicitly_unverified_if_no_integrity(self):
        result, fake = self.run_probe(lambda packet, _: response(turn.ALLOCATE_ERROR, packet[8:20], error_attrs()))
        self.assertFalse(result["allocated"])
        self.assertEqual(result["reason"], "credential_rejected_401")
        self.assertEqual(result["response_integrity"], "unavailable_on_auth_rejection")
        self.assertEqual(len(fake.sent), 2)
        text = json.dumps(turn._check("wrong_pair", result, False))
        self.assertNotIn("private", text)

    def test_stale_nonce_retry_must_be_authenticated(self):
        def callback(packet, count):
            tx = packet[8:20]
            if count == 1: return response(turn.ALLOCATE_ERROR, tx, error_attrs())
            if count == 2: return response(turn.ALLOCATE_ERROR, tx, error_attrs(438, b"fresh-nonce"), self.key)
            self.assertIn(b"fresh-nonce", packet)
            return response(turn.ALLOCATE_SUCCESS, tx, success_attrs(), self.key)
        result, fake = self.run_probe(callback)
        self.assertTrue(result["allocated"])
        self.assertEqual(len(fake.sent), 3)
        def unauthenticated(packet, count):
            return response(turn.ALLOCATE_ERROR, packet[8:20], error_attrs(401 if count == 1 else 438))
        with self.assertRaisesRegex(turn.ProbeError, "stale_nonce_response_integrity_invalid"):
            self.run_probe(unauthenticated)

    def test_malformed_transaction_fingerprint_and_attributes_fail_closed(self):
        tx = b"t" * 12
        valid = response(turn.ALLOCATE_ERROR, tx, error_attrs())
        corrupted = valid[:-1] + bytes([valid[-1] ^ 1])
        for packet, transaction in [(valid, b"x" * 12), (valid[:-1], tx), (corrupted, tx), (b"bad", tx)]:
            with self.subTest(packet_size=len(packet)), self.assertRaises(turn.ProbeError):
                turn.parse_message(packet, transaction)
        duplicate = response(turn.ALLOCATE_ERROR, tx, error_attrs() + turn.attribute(turn.NONCE, b"duplicate"))
        with self.assertRaisesRegex(turn.ProbeError, "duplicate"):
            turn.parse_message(duplicate, tx)

    def test_integrity_verifier_excludes_fingerprint_but_includes_prior_attributes(self):
        tx = b"a" * 12
        packet = response(turn.ALLOCATE_SUCCESS, tx, success_attrs(), self.key)
        _, fields = turn.parse_message(packet, tx)
        self.assertTrue(turn.verify_integrity(packet, fields, self.key))
        self.assertFalse(turn.verify_integrity(packet, fields, b"different-key"))
        # A valid HMAC followed by attacker-controlled allocation fields must not authenticate
        # those fields merely because its FINGERPRINT was recomputed.
        unsigned_tail = turn.message(turn.ALLOCATE_SUCCESS, tx, b"", self.key)
        unsigned_tail = unsigned_tail[:2] + struct.pack("!H", len(unsigned_tail) - 20 + len(success_attrs())) + unsigned_tail[4:] + success_attrs()
        prefix = unsigned_tail[:2] + struct.pack("!H", len(unsigned_tail) - 20 + 8) + unsigned_tail[4:]
        packet = prefix + turn.attribute(turn.FINGERPRINT, struct.pack("!I", zlib.crc32(prefix) ^ 0x5354554E))
        _, fields = turn.parse_message(packet, tx)
        self.assertFalse(turn.verify_integrity(packet, fields, self.key))

    def test_fixture_boundaries_do_not_enable_peer_loopback_or_expose_secret(self):
        config = turn._turn_config("temporary-secret")
        self.assertNotIn("allow-loopback-peers", config)
        self.assertIn("log-file=/dev/null", config)
        self.assertIn("no-stdout-log", config)
        self.assertIn("relay-threads=1", config)
        for ttl in (0, 2, 31):
            with self.assertRaisesRegex(turn.ProbeError, "fixture_ttl_out_of_range"):
                turn.run(ttl)
        fake = type("Result", (), {"stdout": b'{"allocated":false,"reason":"credential_rejected_401","response_integrity":"unavailable_on_auth_rejection","secret":"leak"}', "returncode": 0})()
        with patch.object(turn, "_docker", return_value=fake), self.assertRaisesRegex(turn.ProbeError, "allocation_probe_failed"):
            turn._run_probe("container", "old", {})


if __name__ == "__main__":
    unittest.main()
