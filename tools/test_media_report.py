"""Tests for the redacted media-report validator."""

from __future__ import annotations

import copy
import json
import unittest
from pathlib import Path

from media_report import EXPECTED_UNITS, load_report, validate_report


ROOT = Path(__file__).resolve().parents[1]
SAMPLE = ROOT / "openspec/changes/media-quality-validation/samples/mac-selftest-4k60-v1.json"
SCHEMA = ROOT / "openspec/changes/media-quality-validation/measurement-report-v1.schema.json"


class MediaReportTests(unittest.TestCase):
    def test_sanitized_mac_selftest_sample_parses_with_unmeasured_metrics_explicit(self) -> None:
        report = load_report(SAMPLE)
        self.assertEqual(report["run"]["test_type"], "local-loopback")
        self.assertEqual(report["outcome"]["status"], "skipped")
        self.assertEqual(report["measurements"]["received_frames"]["status"], "unmeasured")
        self.assertEqual(report["measurements"]["e2e_p50_ms"]["status"], "unmeasured")
        self.assertEqual(report["measurements"]["e2e_p95_ms"]["status"], "unmeasured")
        self.assertEqual(report["measurements"]["interval_e2e_summary_ms"]["status"], "unmeasured")

    def test_schema_and_parser_share_the_same_required_metric_set(self) -> None:
        schema = json.loads(SCHEMA.read_text(encoding="utf-8"))
        schema_metrics = schema["$defs"]["measurements"]["required"]
        self.assertEqual(set(schema_metrics), set(EXPECTED_UNITS))
        self.assertEqual(set(schema["$defs"]["measurements"]["properties"]), set(EXPECTED_UNITS))

    def test_missing_measurement_is_rejected_instead_of_silently_dropped(self) -> None:
        report = copy.deepcopy(load_report(SAMPLE))
        del report["measurements"]["displayed_frames"]
        self.assertTrue(any("displayed_frames" in error and "missing" in error for error in validate_report(report)))

    def test_unmeasured_metric_cannot_carry_a_guess_or_a_unit(self) -> None:
        report = copy.deepcopy(load_report(SAMPLE))
        report["measurements"]["gpu_percent"]["value"] = 0
        report["measurements"]["gpu_percent"]["unit"] = "%"
        errors = validate_report(report)
        self.assertTrue(any("gpu_percent" in error and "unexpected field" in error for error in errors))

    def test_measured_metric_requires_expected_unit_and_source(self) -> None:
        report = copy.deepcopy(load_report(SAMPLE))
        report["measurements"]["time_to_first_frame_received_ms"] = {
            "status": "measured", "value": 33, "unit": "seconds"
        }
        errors = validate_report(report)
        self.assertTrue(any("time_to_first_frame_received_ms.unit" in error for error in errors))
        self.assertTrue(any("time_to_first_frame_received_ms" in error and "missing" in error for error in errors))

    def test_non_finite_numbers_are_rejected_in_report_metrics_and_requests(self) -> None:
        report = copy.deepcopy(load_report(SAMPLE))
        report["measurements"]["encode_time_ms"] = {
            "status": "measured", "value": float("nan"), "unit": "ms", "source": "fixture"
        }
        report["stream"]["requested"]["fps"] = float("inf")
        errors = validate_report(report)
        self.assertTrue(any("measurements.encode_time_ms.value" in error for error in errors))
        self.assertTrue(any("stream.requested.fps" in error for error in errors))

    def test_session_p50_cannot_exceed_p95(self) -> None:
        report = copy.deepcopy(load_report(SAMPLE))
        report["measurements"]["e2e_p50_ms"] = {
            "status": "measured", "value": 30, "unit": "ms", "source": "synthetic test value"
        }
        report["measurements"]["e2e_p95_ms"] = {
            "status": "measured", "value": 20, "unit": "ms", "source": "synthetic test value"
        }
        self.assertTrue(any("p50 must not exceed p95" in error for error in validate_report(report)))

    def test_report_rejects_private_addresses_and_sensitive_field_names(self) -> None:
        report = copy.deepcopy(load_report(SAMPLE))
        report["network"]["conditions"] = "connected to 192.168.1.17"
        report["debug_token"] = "redacted"
        errors = validate_report(report)
        self.assertTrue(any("raw IP addresses" in error for error in errors))
        self.assertTrue(any("sensitive field names" in error for error in errors))

    def test_report_rejects_mac_address_and_credential_assignment_in_values(self) -> None:
        report = copy.deepcopy(load_report(SAMPLE))
        report["host"]["model"] = "device AA:BB:CC:DD:EE:FF"
        report["outcome"]["reason"] = "invite=should-not-be-stored"
        errors = validate_report(report)
        self.assertTrue(any("MAC addresses" in error for error in errors))
        self.assertTrue(any("credential assignments" in error for error in errors))


if __name__ == "__main__":
    unittest.main()
