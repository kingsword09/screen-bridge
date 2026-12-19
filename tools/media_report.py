#!/usr/bin/env python3
"""Validate a redacted ScreenBridge media measurement report without dependencies."""

from __future__ import annotations

import json
import math
import re
import sys
from datetime import datetime
from pathlib import Path
from typing import Any


SCHEMA_ID = "screenbridge.media-measurement-report"
SCHEMA_VERSION = "1.0"

EXPECTED_UNITS = {
    "session_duration_seconds": "s",
    "captured_frames": "frames",
    "encoded_frames": "frames",
    "received_frames": "frames",
    "displayed_frames": "frames",
    "dropped_frames_encoder": "frames",
    "dropped_frames_network": "frames",
    "dropped_frames_decode": "frames",
    "dropped_frames_display": "frames",
    "capture_fps": "fps",
    "encode_fps": "fps",
    "received_fps": "fps",
    "displayed_fps": "fps",
    "time_to_first_frame_received_ms": "ms",
    "time_to_first_frame_decoded_ms": "ms",
    "time_to_first_frame_displayed_ms": "ms",
    "encode_time_ms": "ms",
    "decode_time_ms": "ms",
    "e2e_p50_ms": "ms",
    "e2e_p95_ms": "ms",
    "interval_e2e_summary_ms": "ms",
    "bitrate_mbps": "Mbit/s",
    "network_rtt_ms": "ms",
    "packet_loss_percent": "%",
    "cpu_percent": "%",
    "gpu_percent": "%",
    "memory_mib": "MiB",
    "power_watts": "W",
    "thermal_state": "state",
}

NUMERIC_METRICS = set(EXPECTED_UNITS) - {"interval_e2e_summary_ms", "thermal_state"}
OBJECT_METRICS = {"interval_e2e_summary_ms"}
STRING_METRICS = {"thermal_state"}
TEST_TYPES = {"real-device", "local-loopback", "emulator", "ci"}
OUTCOME_STATUSES = {"pass", "fail", "partial", "unsupported", "skipped", "pending", "blocked"}
NETWORK_TYPES = {"wired", "wifi", "local-loopback", "internet", "other", "unmeasured"}
NETWORK_PATHS = {"local-loopback", "lan-direct", "internet-direct", "turn-relay", "other", "unmeasured"}

_SENSITIVE_KEY = re.compile(r"pass(?:word)?|passphrase|invite(?:_?code)?|token|secret|credential|private.?key|hostname|computer.?name|serial|mac.?address|ip.?address|username|email|screenshot|frame.?data|bitstream|dump.?path", re.IGNORECASE)
_IPV4 = re.compile(
    r"(?<![\w.])(?:25[0-5]|2[0-4]\d|1?\d?\d)"
    r"(?:\.(?:25[0-5]|2[0-4]\d|1?\d?\d)){3}(?![\w.])"
)
_MAC_ADDRESS = re.compile(r"\b[0-9a-fA-F]{2}(?:[:-][0-9a-fA-F]{2}){5}\b")
_CREDENTIAL_ASSIGNMENT = re.compile(r"\b(?:pass(?:word)?|invite|token|secret)\b\s*[:=]", re.IGNORECASE)
_PRIVATE_KEY = re.compile(r"-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----", re.IGNORECASE)


def _is_number(value: Any) -> bool:
    if isinstance(value, bool):
        return False
    if isinstance(value, int):
        return True
    return isinstance(value, float) and math.isfinite(value)


def _require_object(value: Any, path: str, errors: list[str]) -> dict[str, Any] | None:
    if not isinstance(value, dict):
        errors.append(f"{path}: must be an object")
        return None
    return value


def _required_keys(obj: dict[str, Any], keys: set[str], path: str, errors: list[str]) -> None:
    missing = sorted(keys - obj.keys())
    if missing:
        errors.append(f"{path}: missing required field(s): {', '.join(missing)}")


def _only_keys(obj: dict[str, Any], keys: set[str], path: str, errors: list[str]) -> None:
    extra = sorted(obj.keys() - keys)
    if extra:
        errors.append(f"{path}: unexpected field(s): {', '.join(extra)}")


def _nonempty_string(obj: dict[str, Any], key: str, path: str, errors: list[str]) -> None:
    value = obj.get(key)
    if not isinstance(value, str) or not value.strip():
        errors.append(f"{path}.{key}: must be a non-empty string")


def _validate_metric(name: str, value: Any, errors: list[str]) -> None:
    path = f"measurements.{name}"
    metric = _require_object(value, path, errors)
    if metric is None:
        return

    status = metric.get("status")
    if status == "unmeasured":
        _only_keys(metric, {"status", "reason"}, path, errors)
        _nonempty_string(metric, "reason", path, errors)
        return
    if status != "measured":
        errors.append(f"{path}.status: must be 'measured' or 'unmeasured'")
        return

    allowed = {"status", "value", "unit", "source", "aggregation", "sample_count", "sample_window_ms"}
    _only_keys(metric, allowed, path, errors)
    _required_keys(metric, {"status", "value", "unit", "source"}, path, errors)
    if metric.get("unit") != EXPECTED_UNITS[name]:
        errors.append(f"{path}.unit: expected {EXPECTED_UNITS[name]!r}")
    _nonempty_string(metric, "source", path, errors)
    if "aggregation" in metric:
        _nonempty_string(metric, "aggregation", path, errors)
    for key in ("sample_count", "sample_window_ms"):
        if key in metric and (not isinstance(metric[key], int) or isinstance(metric[key], bool) or metric[key] < 1):
            errors.append(f"{path}.{key}: must be a positive integer")

    metric_value = metric.get("value")
    if name in NUMERIC_METRICS:
        if not _is_number(metric_value) or metric_value < 0:
            errors.append(f"{path}.value: must be a non-negative number")
    elif name in OBJECT_METRICS:
        summary = _require_object(metric_value, f"{path}.value", errors)
        if summary is not None:
            required = {"median_interval_mean_ms", "median_interval_p95_ms"}
            _only_keys(summary, required, f"{path}.value", errors)
            _required_keys(summary, required, f"{path}.value", errors)
            for key, number in summary.items():
                if not _is_number(number) or number < 0:
                    errors.append(f"{path}.value.{key}: must be a non-negative number")
    elif name in STRING_METRICS and (not isinstance(metric_value, str) or not metric_value.strip()):
        errors.append(f"{path}.value: must be a non-empty string")


def _check_private_data(value: Any, path: str, errors: list[str]) -> None:
    if isinstance(value, dict):
        for key, child in value.items():
            if _SENSITIVE_KEY.search(str(key)):
                errors.append(f"{path}.{key}: sensitive field names are not allowed")
            _check_private_data(child, f"{path}.{key}", errors)
    elif isinstance(value, list):
        for index, child in enumerate(value):
            _check_private_data(child, f"{path}[{index}]", errors)
    elif isinstance(value, str):
        if _IPV4.search(value):
            errors.append(f"{path}: raw IP addresses are not allowed")
        if _MAC_ADDRESS.search(value):
            errors.append(f"{path}: MAC addresses are not allowed")
        if _CREDENTIAL_ASSIGNMENT.search(value):
            errors.append(f"{path}: credential assignments are not allowed")
        if _PRIVATE_KEY.search(value):
            errors.append(f"{path}: private keys are not allowed")


def validate_report(report: Any) -> list[str]:
    """Return all schema, unit, and redaction errors; never include report values in errors."""
    errors: list[str] = []
    root = _require_object(report, "report", errors)
    if root is None:
        return errors

    root_keys = {"schema", "schema_version", "run", "outcome", "host", "viewer", "display", "stream", "network", "measurements"}
    _only_keys(root, root_keys, "report", errors)
    _required_keys(root, root_keys, "report", errors)
    if root.get("schema") != SCHEMA_ID:
        errors.append("schema: unsupported report schema")
    if root.get("schema_version") != SCHEMA_VERSION:
        errors.append("schema_version: unsupported report version")

    run = _require_object(root.get("run"), "run", errors)
    if run is not None:
        run_keys = {"id", "recorded_at_utc", "screenbridge_version", "commit", "test_type"}
        _only_keys(run, run_keys, "run", errors)
        _required_keys(run, run_keys, "run", errors)
        for key in ("id", "screenbridge_version", "commit"):
            _nonempty_string(run, key, "run", errors)
        if isinstance(run.get("commit"), str) and not re.fullmatch(r"(?:[0-9a-f]{7,40}|unknown)", run["commit"]):
            errors.append("run.commit: must be a redacted git commit hash or 'unknown'")
        timestamp = run.get("recorded_at_utc")
        if isinstance(timestamp, str):
            try:
                parsed = datetime.fromisoformat(timestamp.replace("Z", "+00:00"))
                if parsed.tzinfo is None:
                    raise ValueError("timezone required")
            except ValueError:
                errors.append("run.recorded_at_utc: must be an ISO-8601 timestamp with timezone")
        if run.get("test_type") not in TEST_TYPES:
            errors.append("run.test_type: unsupported test type")

    outcome = _require_object(root.get("outcome"), "outcome", errors)
    if outcome is not None:
        _only_keys(outcome, {"status", "reason"}, "outcome", errors)
        _required_keys(outcome, {"status", "reason"}, "outcome", errors)
        if outcome.get("status") not in OUTCOME_STATUSES:
            errors.append("outcome.status: unsupported outcome")
        _nonempty_string(outcome, "reason", "outcome", errors)

    platform_keys = {"model", "os_version", "gpu", "driver", "media_path", "codec"}
    for key in ("host", "viewer"):
        platform = _require_object(root.get(key), key, errors)
        if platform is not None:
            _only_keys(platform, platform_keys, key, errors)
            _required_keys(platform, platform_keys, key, errors)
            for field in platform_keys:
                _nonempty_string(platform, field, key, errors)

    display = _require_object(root.get("display"), "display", errors)
    if display is not None:
        _only_keys(display, {"model", "native_mode"}, "display", errors)
        _required_keys(display, {"model", "native_mode"}, "display", errors)
        _nonempty_string(display, "model", "display", errors)
        _nonempty_string(display, "native_mode", "display", errors)

    stream = _require_object(root.get("stream"), "stream", errors)
    if stream is not None:
        _only_keys(stream, {"requested", "negotiated"}, "stream", errors)
        _required_keys(stream, {"requested", "negotiated"}, "stream", errors)
        requested = _require_object(stream.get("requested"), "stream.requested", errors)
        if requested is not None:
            request_keys = {"width_px", "height_px", "fps", "codec", "bitrate_mbps"}
            _only_keys(requested, request_keys, "stream.requested", errors)
            _required_keys(requested, request_keys, "stream.requested", errors)
            for field in ("width_px", "height_px"):
                size = requested.get(field)
                if size != "native" and (not isinstance(size, int) or isinstance(size, bool) or size < 1):
                    errors.append(f"stream.requested.{field}: must be a positive integer or 'native'")
            for field in ("fps", "bitrate_mbps"):
                if not _is_number(requested.get(field)) or requested[field] <= 0:
                    errors.append(f"stream.requested.{field}: must be positive")
            _nonempty_string(requested, "codec", "stream.requested", errors)

        negotiated = _require_object(stream.get("negotiated"), "stream.negotiated", errors)
        if negotiated is not None:
            if negotiated.get("status") == "measured":
                keys = {"status", "value", "source"}
                _only_keys(negotiated, keys, "stream.negotiated", errors)
                _required_keys(negotiated, keys, "stream.negotiated", errors)
                _nonempty_string(negotiated, "source", "stream.negotiated", errors)
                values = _require_object(negotiated.get("value"), "stream.negotiated.value", errors)
                if values is not None:
                    value_keys = {"width_px", "height_px", "fps", "codec", "bitrate_mbps"}
                    _only_keys(values, value_keys, "stream.negotiated.value", errors)
                    _required_keys(values, value_keys - {"bitrate_mbps"}, "stream.negotiated.value", errors)
                    for field in ("width_px", "height_px"):
                        size = values.get(field)
                        if field in values and size != "native" and (not isinstance(size, int) or isinstance(size, bool) or size < 1):
                            errors.append(f"stream.negotiated.value.{field}: must be a positive integer or 'native'")
                    for field in ("fps", "bitrate_mbps"):
                        if field in values and (not _is_number(values[field]) or values[field] <= 0):
                            errors.append(f"stream.negotiated.value.{field}: must be positive")
                    if "codec" in values:
                        _nonempty_string(values, "codec", "stream.negotiated.value", errors)
            elif negotiated.get("status") == "unmeasured":
                _only_keys(negotiated, {"status", "reason"}, "stream.negotiated", errors)
                _required_keys(negotiated, {"status", "reason"}, "stream.negotiated", errors)
                _nonempty_string(negotiated, "reason", "stream.negotiated", errors)
            else:
                errors.append("stream.negotiated.status: must be measured or unmeasured")

    network = _require_object(root.get("network"), "network", errors)
    if network is not None:
        network_keys = {"type", "interface", "path", "conditions"}
        _only_keys(network, network_keys, "network", errors)
        _required_keys(network, network_keys, "network", errors)
        for field in ("interface", "conditions"):
            _nonempty_string(network, field, "network", errors)
        if network.get("type") not in NETWORK_TYPES:
            errors.append("network.type: unsupported network type")
        if network.get("path") not in NETWORK_PATHS:
            errors.append("network.path: unsupported network path")

    measurements = _require_object(root.get("measurements"), "measurements", errors)
    if measurements is not None:
        _only_keys(measurements, set(EXPECTED_UNITS), "measurements", errors)
        _required_keys(measurements, set(EXPECTED_UNITS), "measurements", errors)
        for name in EXPECTED_UNITS:
            if name in measurements:
                _validate_metric(name, measurements[name], errors)

        p50 = measurements.get("e2e_p50_ms")
        p95 = measurements.get("e2e_p95_ms")
        if (isinstance(p50, dict) and p50.get("status") == "measured"
                and isinstance(p95, dict) and p95.get("status") == "measured"
                and _is_number(p50.get("value")) and _is_number(p95.get("value"))
                and p50["value"] > p95["value"]):
            errors.append("measurements.e2e_p50_ms: p50 must not exceed p95")

    _check_private_data(root, "report", errors)
    return errors


def load_report(path: str | Path) -> dict[str, Any]:
    """Load and validate a JSON report, raising ValueError without echoing report contents."""
    try:
        report = json.loads(Path(path).read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise ValueError(f"could not read valid JSON report: {exc.__class__.__name__}") from None
    errors = validate_report(report)
    if errors:
        raise ValueError("invalid media report:\n- " + "\n- ".join(errors))
    return report


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print("usage: python3 tools/media_report.py REPORT.json", file=sys.stderr)
        return 2
    try:
        report = load_report(argv[1])
    except ValueError as exc:
        print(str(exc), file=sys.stderr)
        return 1
    print(f"valid media report v{report['schema_version']}: {report['run']['id']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
