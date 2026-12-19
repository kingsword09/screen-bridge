from __future__ import annotations

import copy
import json
import subprocess
import unittest
from unittest import mock

import coturn_relay_probe as probe


def valid_report():
    candidate_counts = {"host": 0, "srflx": 0, "prflx": 0, "relay": 1, "unknown": 0}
    path = {"selected_local_type": "relay", "selected_remote_type": "relay",
            "local_candidate_counts": candidate_counts, "remote_candidate_counts": candidate_counts}
    return {"ready": True, "scope": "internal_real_coturn_relay_pake_synthetic_payload",
            "viewer": copy.deepcopy(path), "host": copy.deepcopy(path), "pake_confirmed": True,
            "bidirectional_control_verified": True, "large_control_fragmentation_verified": True,
            "bidirectional_media_verified": True, "fresh_wrong_pake_rejected_by_both_peers": True,
            "public_network_nat_device_media_and_ui": "not_checked"}


class CoturnRelayProbeTests(unittest.TestCase):
    def test_valid_strict_report_is_preserved(self):
        value = valid_report()
        self.assertEqual(value, probe.validate_report(value))

    def test_direct_candidate_or_unconfirmed_nomination_is_rejected(self):
        for path, key, value in (
            ("viewer", "selected_local_type", "host"),
            ("host", "selected_remote_type", None),
        ):
            report = valid_report()
            report[path][key] = value
            with self.assertRaises(probe.RelayProbeError):
                probe.validate_report(report)
        for field in ("host", "srflx", "prflx", "unknown"):
            report = valid_report()
            report["host"]["remote_candidate_counts"][field] = 1
            with self.assertRaises(probe.RelayProbeError):
                probe.validate_report(report)

    def test_missing_unknown_count_or_boolean_count_cannot_look_like_relay(self):
        for bad in (True, -1, 65):
            report = valid_report()
            report["viewer"]["local_candidate_counts"]["relay"] = bad
            with self.assertRaises(probe.RelayProbeError):
                probe.validate_report(report)
        report = valid_report()
        del report["viewer"]["local_candidate_counts"]["unknown"]
        with self.assertRaises(probe.RelayProbeError):
            probe.validate_report(report)

    def test_payload_or_secret_fields_are_not_allowed_in_report(self):
        for container, field in ((None, "raw_sdp"), ("viewer", "address")):
            report = valid_report()
            (report if container is None else report[container])[field] = "must-not-be-output"
            with self.assertRaises(probe.RelayProbeError):
                probe.validate_report(report)

    def test_no_public_claim_or_failed_security_check_can_pass(self):
        report = valid_report()
        report["public_network_nat_device_media_and_ui"] = "passed"
        with self.assertRaises(probe.RelayProbeError):
            probe.validate_report(report)
        for field in ("pake_confirmed", "fresh_wrong_pake_rejected_by_both_peers", "bidirectional_media_verified"):
            report = valid_report()
            report[field] = False
            with self.assertRaises(probe.RelayProbeError):
                probe.validate_report(report)

    def test_rust_failure_reason_accepts_only_fixed_stage_codes(self):
        allowed = {"ready": False, "scope": probe.RUST_SCOPE, "reason": "ice_negotiation_failed"}
        self.assertEqual("rust_ice_negotiation_failed", probe._rust_failure_reason(json.dumps(allowed).encode()))
        self.assertEqual("rust_probe_output_empty", probe._rust_failure_reason(b"  \n"))
        self.assertEqual("rust_probe_output_invalid", probe._rust_failure_reason(b"unstructured output"))
        for invalid, expected in (
            ({**allowed, "reason": "ice_negotiation_failed at 10.0.0.3"}, "rust_failure_stage_unrecognized"),
            ({**allowed, "raw_sdp": "candidate:private"}, "rust_failure_schema_invalid"),
            ({**allowed, "scope": "public_wan_passed"}, "rust_failure_scope_invalid"),
            ({**allowed, "ready": True}, "rust_failure_fields_invalid"),
        ):
            self.assertEqual(expected, probe._rust_failure_reason(json.dumps(invalid).encode()))
        self.assertEqual("rust_probe_output_invalid", probe._rust_failure_reason(b"raw container log with credentials"))

    def test_every_rust_fixed_stage_survives_strict_failure_parser(self):
        for reason in probe.RUST_FAILURE_REASONS:
            report = {"ready": False, "scope": probe.RUST_SCOPE, "reason": reason}
            self.assertEqual(f"rust_{reason}", probe._rust_failure_reason(json.dumps(report).encode()))

    def test_cleanup_attempts_both_removals_and_both_observations_after_failure(self):
        responses = [probe.RelayProbeError("local_container_command_failed"),
                     subprocess.CompletedProcess([], 0, stdout=b"", stderr=b""),
                     subprocess.CompletedProcess([], 0, stdout=b"", stderr=b""),
                     subprocess.CompletedProcess([], 0, stdout=b"", stderr=b""),
                     subprocess.CompletedProcess([], 0, stdout=b"", stderr=b"")]
        with mock.patch.object(probe, "_docker", side_effect=responses) as docker:
            self.assertFalse(probe._cleanup(["turn"], "network", "project", {}))
        self.assertEqual(5, docker.call_count)

    def test_cleanup_removes_every_container_discovered_by_run_label(self):
        responses = [subprocess.CompletedProcess([], 0, stdout=b"0123456789ab\n", stderr=b""),
                     subprocess.CompletedProcess([], 0, stdout=b"", stderr=b""),
                     subprocess.CompletedProcess([], 0, stdout=b"", stderr=b""),
                     subprocess.CompletedProcess([], 0, stdout=b"", stderr=b""),
                     subprocess.CompletedProcess([], 0, stdout=b"", stderr=b"")]
        with mock.patch.object(probe, "_docker", side_effect=responses) as docker:
            self.assertTrue(probe._cleanup(["turn", "probe"], "network", "project", {}))
        self.assertEqual(5, docker.call_count)
        self.assertEqual(["rm", "--force", "0123456789ab"], docker.call_args_list[1].args[0])


if __name__ == "__main__":
    unittest.main()
