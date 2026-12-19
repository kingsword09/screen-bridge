#!/usr/bin/env python3
"""Opt-in converter from a Mac self-test run to a redacted media report JSON file.

This wrapper is never called by normal ScreenBridge sessions. Use ``--selftest`` explicitly to
launch the existing local test, or pass captured stdout/telemetry files for offline conversion.
Raw stdout and JSONL are parsed locally and are never copied into the generated report.
"""

from __future__ import annotations

import argparse
import json
import math
import os
import platform
import re
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

try:
    from .media_report import EXPECTED_UNITS, SCHEMA_ID, SCHEMA_VERSION, validate_report
except ImportError:  # Executed directly as ``python3 tools/media_benchmark.py``.
    from media_report import EXPECTED_UNITS, SCHEMA_ID, SCHEMA_VERSION, validate_report


ROOT = Path(__file__).resolve().parents[1]
SELFTEST_SCRIPT = ROOT / "tools/selftest-mac.sh"
TELEMETRY_PATH = Path.home() / "Library/Logs/ScreenBridge/selftest-telemetry.jsonl"
PACKAGE_MANIFEST = ROOT / "client/Cargo.toml"


def _run(command: list[str]) -> str:
    try:
        result = subprocess.run(command, check=True, capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.SubprocessError):
        return ""
    return result.stdout.strip()


def collect_local_metadata() -> dict[str, str]:
    """Collect generic local model/display metadata without hostnames or unique identifiers."""
    if sys.platform != "darwin":
        raise RuntimeError("local metadata collection is currently supported only on macOS")
    model = _run(["sysctl", "-n", "hw.model"]) or "未测"
    os_version = _run(["sw_vers", "-productVersion"]) or platform.mac_ver()[0] or "未测"
    os_build = _run(["sw_vers", "-buildVersion"])
    if os_build:
        os_version = f"macOS {os_version} ({os_build})"
    display_model = "未测"
    display_mode = "未测"
    gpu = "未测"
    profiler = _run(["system_profiler", "SPDisplaysDataType"])
    if profiler:
        display = re.search(r"(?m)^\s{8}([^:\n]+):\s*$", profiler)
        if display:
            display_model = display.group(1).strip()
        mode = re.search(r"(?m)^\s*Resolution:\s*(.+?)\s*$", profiler)
        if mode:
            display_mode = mode.group(1).strip()
        chipset = re.search(r"(?m)^\s*Chipset Model:\s*(.+?)\s*$", profiler)
        if chipset:
            gpu = chipset.group(1).strip()
    version_text = PACKAGE_MANIFEST.read_text(encoding="utf-8")
    version_match = re.search(r'(?ms)^\[package\].*?^version\s*=\s*"([^"]+)"', version_text)
    commit = _run(["git", "-C", str(ROOT), "rev-parse", "--short", "HEAD"]) or "unknown"
    return {
        "model": model,
        "os_version": os_version,
        "display_model": display_model,
        "display_mode": display_mode,
        "gpu": gpu,
        "screenbridge_version": version_match.group(1) if version_match else "unknown",
        "commit": commit,
    }


def parse_jsonl(path: str | Path, not_before_ms: int | None = None) -> list[dict[str, Any]]:
    events: list[dict[str, Any]] = []
    for line in Path(path).read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        if not isinstance(event, dict) or not isinstance(event.get("ts_ms"), (int, float)):
            continue
        if not_before_ms is None or event["ts_ms"] >= not_before_ms:
            events.append(event)
    return events


def primary_session(events: list[dict[str, Any]]) -> tuple[dict[str, Any] | None, list[dict[str, Any]], dict[str, Any] | None]:
    """Return first session with media intervals, ignoring subsequent negative/reconnect probes."""
    starts = [i for i, event in enumerate(events) if event.get("event") == "session_start"]
    for start_index in starts:
        start = events[start_index]
        next_start = next((i for i in starts if i > start_index), len(events))
        chunk = events[start_index + 1 : next_start]
        intervals = [e for e in chunk if e.get("event") == "interval" and isinstance(e.get("host"), dict)]
        if intervals:
            end = next((e for e in chunk if e.get("event") == "session_end"), None)
            # The built-in self-test resizes its stream during functional checks. Keep the first
            # stable stream profile for this report; do not blend pre/post-resize FPS or latency.
            resize_at = next((i for i, e in enumerate(chunk) if e.get("event") == "stream_resize"), None)
            if resize_at is not None:
                resize_ts = chunk[resize_at].get("ts_ms")
                if isinstance(resize_ts, (int, float)):
                    intervals = [e for e in intervals if e.get("ts_ms", 0) < resize_ts]
            if not intervals:
                continue
            return start, intervals, end
    return None, [], None


def _measured(value: Any, unit: str, source: str, **extra: Any) -> dict[str, Any]:
    return {"status": "measured", "value": value, "unit": unit, "source": source, **extra}


def _unmeasured(reason: str) -> dict[str, str]:
    return {"status": "unmeasured", "reason": reason}


def _empty_measurements() -> dict[str, dict[str, Any]]:
    return {name: _unmeasured("该次 self-test 输出没有可验证的该项测量") for name in EXPECTED_UNITS}


def _positive_integer(value: Any) -> bool:
    return isinstance(value, int) and not isinstance(value, bool) and value > 0


def _positive_number(value: Any) -> bool:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        return False
    try:
        normalized = float(value)
    except OverflowError:
        return False
    return math.isfinite(normalized) and normalized > 0


def _skipped_reason(stdout: str) -> str:
    """Describe why a self-test skipped without retaining bundle paths or raw output."""
    if "no ScreenBridge executable in the selected app bundle" in stdout:
        return "指定的 self-test app bundle 不可用；程序未启动、未捕获屏幕，也未复用旧 telemetry。"
    if "自测不会自动请求授权" in stdout:
        return "屏幕录制授权预检未通过；self-test 未请求授权、未捕获屏幕，也未复用旧 telemetry。"
    return "self-test 未运行媒体路径；未复用旧 telemetry。"


def build_report(
    stdout: str,
    events: list[dict[str, Any]],
    metadata: dict[str, str],
    *,
    recorded_at: datetime | None = None,
    return_code: int | None = 0,
) -> dict[str, Any]:
    """Build schema v1 report using only explicit console metrics and first session telemetry."""
    explicitly_skipped = return_code == 2 or "跳过：" in stdout or "self-test skipped" in stdout.lower()
    media_output_present = "第一帧：" in stdout and "画面：" in stdout
    if explicitly_skipped or (return_code is None and not media_output_present):
        # Offline stdout has no run start timestamp. Do not pair it with whichever telemetry log
        # happens to be present unless stdout itself proves a complete media session occurred.
        events = []
    start, intervals, end = primary_session(events)
    measurements = _empty_measurements()
    requested = {
        "width_px": "native",
        "height_px": "native",
        "fps": 60,
        "codec": "unmeasured",
        "bitrate_mbps": 20.0,
    }
    negotiated: dict[str, Any] = {"status": "unmeasured", "reason": "没有符合条件的 self-test session_start 遥测"}
    codec = "unmeasured"
    status = "partial"
    reason = "已生成脱敏 benchmark 摘要；未由现有 self-test 观察到的指标保留 unmeasured。"
    timestamp = recorded_at or datetime.now(timezone.utc)

    if start is not None:
        width, height = start.get("width"), start.get("height")
        fps = start.get("target_fps")
        kbps = start.get("target_kbps")
        negotiated_fps = start.get("negotiated_fps")
        negotiated_kbps = start.get("negotiated_kbps")
        raw_codec = start.get("codec")
        codec = raw_codec.strip() if isinstance(raw_codec, str) and re.fullmatch(r"[A-Za-z0-9_.+-]{1,32}", raw_codec.strip()) else "unmeasured"
        if start.get("chroma_444") is True and codec == "HEVC":
            codec = "HEVC_444"
        override = re.search(r"自测分辨率[：:]\s*(\d+)x(\d+)", stdout)
        if override:
            requested["width_px"] = int(override.group(1))
            requested["height_px"] = int(override.group(2))
        if isinstance(fps, (int, float)) and fps > 0:
            # session_start target_fps is the active adaptive target, not the original request.
            # The built-in self-test's ViewerParams requests 60 fps and 20 Mbit/s.
            requested["fps"] = 60
        requested_codec = re.search(r"自测编码器请求[：:]\s*(H\.264|HEVC|自动)", stdout)
        if not requested_codec:
            # Backward-compatible self-test output identifies only the explicit H.264 override.
            requested_codec = re.search(r"自测编码器[：:]\s*按 .*? 使用 (H\.264)", stdout)
        requested["codec"] = (
            "auto" if requested_codec and requested_codec.group(1) == "自动"
            else requested_codec.group(1) if requested_codec
            else "unmeasured"
        )
        requested["bitrate_mbps"] = 20.0
        negotiated_complete = (
            _positive_integer(width) and _positive_integer(height)
            and _positive_number(negotiated_fps) and codec != "unmeasured"
        )
        if negotiated_complete:
            negotiated_value: dict[str, Any] = {
                "width_px": width,
                "height_px": height,
                "fps": negotiated_fps,
                "codec": codec,
            }
            if _positive_number(negotiated_kbps):
                negotiated_value["bitrate_mbps"] = negotiated_kbps / 1000
            negotiated = {
                "status": "measured",
                "value": negotiated_value,
                "source": "Mac self-test session_start JSONL; peer identifiers intentionally omitted",
            }
        else:
            negotiated = _unmeasured("session_start lacks a valid negotiated width, height, fps, or codec")

        host_samples = [e["host"] for e in intervals]
        sample_count = len(host_samples)
        sample_window_ms = sample_count * 500
        capture_rates = [float(h["cap_fps"]) for h in host_samples if isinstance(h.get("cap_fps"), (int, float))]
        encode_rates = [float(h["enc_fps"]) for h in host_samples if isinstance(h.get("enc_fps"), (int, float))]
        if len(capture_rates) == sample_count and sample_count:
            measurements["capture_fps"] = _measured(sum(capture_rates) / sample_count, "fps", "host telemetry cap_fps", aggregation="arithmetic mean across 500 ms intervals", sample_count=sample_count, sample_window_ms=sample_window_ms)
        if len(encode_rates) == sample_count and sample_count:
            measurements["encode_fps"] = _measured(sum(encode_rates) / sample_count, "fps", "host telemetry enc_fps", aggregation="arithmetic mean across 500 ms intervals", sample_count=sample_count, sample_window_ms=sample_window_ms)

        dropped = [h.get("enc_dropped") for h in host_samples if isinstance(h.get("enc_dropped"), int)]
        if len(dropped) == sample_count:
            measurements["dropped_frames_encoder"] = _measured(sum(dropped), "frames", "host telemetry enc_dropped", aggregation="sum across 500 ms intervals", sample_count=sample_count, sample_window_ms=sample_window_ms)

        encode_intervals = [float(h["encode_avg_us"]) for h in host_samples if isinstance(h.get("encode_avg_us"), (int, float))]
        if len(encode_intervals) == sample_count and sample_count:
            measurements["encode_time_ms"] = _measured(sum(encode_intervals) / sample_count / 1000, "ms", "host telemetry encode_avg_us", aggregation="arithmetic mean of interval means across 500 ms intervals", sample_count=sample_count, sample_window_ms=sample_window_ms)
        send_samples = [float(h["send_kbps"]) for h in host_samples if isinstance(h.get("send_kbps"), (int, float))]
        if len(send_samples) == sample_count and sample_count:
            measurements["bitrate_mbps"] = _measured(sum(send_samples) / len(send_samples) / 1000, "Mbit/s", "host telemetry send_kbps", aggregation="arithmetic mean across 500 ms intervals", sample_count=sample_count, sample_window_ms=sample_window_ms)

        starts_ms = start.get("ts_ms")
        ending_ms = end.get("ts_ms") if end else (intervals[-1].get("ts_ms") if intervals else None)
        if isinstance(starts_ms, (int, float)) and isinstance(ending_ms, (int, float)) and ending_ms >= starts_ms:
            elapsed = (ending_ms - starts_ms) / 1000
            measurements["session_duration_seconds"] = _measured(elapsed, "s", "session_start/session_end JSONL timestamps")

    first_frame = None if explicitly_skipped else re.search(r"第一帧[：:]\s*(\d+(?:\.\d+)?)\s*ms", stdout)
    if first_frame:
        measurements["time_to_first_frame_received_ms"] = _measured(float(first_frame.group(1)), "ms", "self-test Probe first complete frame received")
    stream_line = None if explicitly_skipped else re.search(r"画面：\s*\d+(?:\.\d+)?\s*s 内\s*(\d+)\s*帧[^\n]*?(\d+(?:\.\d+)?)\s*Mbit/s[^\n]*?RTT\s*(\d+(?:\.\d+)?)\s*ms", stdout)
    if stream_line:
        frame_count, elapsed_seconds, bitrate, rtt = int(stream_line.group(1)), float(re.search(r"画面：\s*(\d+(?:\.\d+)?)\s*s", stdout).group(1)), float(stream_line.group(2)), float(stream_line.group(3))
        measurements["received_frames"] = _measured(frame_count, "frames", "self-test Probe over the explicit 2 s stream observation window")
        measurements["received_fps"] = _measured(frame_count / elapsed_seconds, "fps", "self-test Probe frame count / explicit observation duration", aggregation="average over the printed stream observation window", sample_window_ms=round(elapsed_seconds * 1000))
        measurements["bitrate_mbps"] = _measured(bitrate, "Mbit/s", "self-test Probe stream byte counter", aggregation=f"average over {elapsed_seconds:g} s stream observation window", sample_window_ms=round(elapsed_seconds * 1000))
        measurements["network_rtt_ms"] = _measured(rtt, "ms", "self-test connection summary; not a p95")
    elif not explicitly_skipped and "画面：" in stdout:
        measurements["received_frames"] = _unmeasured("self-test stream line did not contain a parseable frame count and observation window")

    e2e = None if explicitly_skipped else re.search(r"延迟：\s*(\d+) 个 (\d+) ms 区间的中位数：采集→交给解码\s*([\d.]+) ms（p95\s*([\d.]+)）", stdout)
    if e2e:
        count, window_ms, mean_ms, p95_ms = int(e2e.group(1)), int(e2e.group(2)), float(e2e.group(3)), float(e2e.group(4))
        measurements["interval_e2e_summary_ms"] = _measured(
            {"median_interval_mean_ms": mean_ms, "median_interval_p95_ms": p95_ms},
            "ms",
            "self-test telemetry summary; interval statistics only",
            aggregation="median of interval means and median of interval p95s; not whole-session frame percentiles",
            sample_count=count,
            sample_window_ms=window_ms,
        )

    if return_code == 2:
        status, reason = "skipped", _skipped_reason(stdout)
    elif return_code not in (None, 0, 1):
        status, reason = "blocked", f"self-test could not launch (exit {return_code}); fields without fresh telemetry remain unmeasured."
    elif return_code == 1:
        status, reason = "fail", "self-test reported one or more failed checks; any emitted measurements remain local loopback evidence only."
    elif return_code == 0:
        status, reason = "pass", "self-test reported all checks passed; this is still local loopback evidence, not cross-device acceptance."
    else:
        status, reason = "partial", "offline report conversion has no self-test exit status; it cannot declare the run passed."
    if explicitly_skipped:
        status, reason = "skipped", _skipped_reason(stdout)
    elif re.search(r"失败\s*[1-9]\d*\s*项", stdout):
        status, reason = "fail", "self-test reported one or more failed checks; any emitted measurements remain local loopback evidence only."
    elif "通过（" in stdout:
        status, reason = "pass", "self-test reported all checks passed; this is still local loopback evidence, not cross-device acceptance."

    report = {
        "schema": SCHEMA_ID,
        "schema_version": SCHEMA_VERSION,
        "run": {
            "id": (recorded_at or timestamp).strftime("%Y%m%d-macos-selftest-loopback"),
            "recorded_at_utc": timestamp.isoformat().replace("+00:00", "Z"),
            "screenbridge_version": metadata.get("screenbridge_version", "unknown"),
            "commit": metadata.get("commit", "unknown") if re.fullmatch(r"[0-9a-f]{7,40}", metadata.get("commit", "")) else "unknown",
            "test_type": "local-loopback",
        },
        "outcome": {"status": status, "reason": reason},
        "host": {
            "model": metadata.get("model", "未测"),
            "os_version": metadata.get("os_version", "未测"),
            "gpu": metadata.get("gpu", "未测"),
            "driver": "系统集成图形驱动；独立驱动版本未测",
            "media_path": "VideoToolbox hardware encoder",
            "codec": codec,
        },
        "viewer": {
            "model": f"同一台 {metadata.get('model', 'macOS 主机')}（本机 viewer）",
            "os_version": metadata.get("os_version", "未测"),
            "gpu": metadata.get("gpu", "未测"),
            "driver": "系统集成图形驱动；独立驱动版本未测",
            "media_path": "VideoToolbox decoder",
            "codec": codec,
        },
        "display": {"model": metadata.get("display_model", "未测"), "native_mode": metadata.get("display_mode", "未测")},
        "stream": {"requested": requested, "negotiated": negotiated},
        "network": {
            "type": "local-loopback",
            "interface": "loopback",
            "path": "local-loopback",
            "conditions": "同机 loopback；未测试物理 LAN、Wi-Fi 或公网。peer 地址与主机标识已省略。",
        },
        "measurements": measurements,
    }
    return report


def _launch_selftest(seconds: int, app: Path | None = None) -> tuple[str, int, int]:
    started_ms = int(datetime.now(timezone.utc).timestamp() * 1000)
    env = os.environ.copy()
    if app is not None:
        # tools/selftest-mac.sh only reads this path; it does not build, sign, copy, or modify the app.
        env["SCREENBRIDGE_APP"] = str(app)
    result = subprocess.run([str(SELFTEST_SCRIPT), str(seconds)], capture_output=True, text=True, check=False, env=env)
    return result.stdout + result.stderr, result.returncode, started_ms


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--selftest", action="store_true", help="explicitly run the Mac loopback self-test")
    source.add_argument("--stdout", type=Path, help="captured self-test stdout (offline mode)")
    parser.add_argument("--app", type=Path, help="existing ScreenBridge.app to run; never builds or re-signs it")
    parser.add_argument("--telemetry", type=Path, help="JSONL telemetry path (default: the Mac self-test telemetry log)")
    parser.add_argument("--seconds", type=int, default=5, help="self-test stream observation duration (used with --selftest)")
    parser.add_argument("--output", type=Path, help="write JSON report here; default prints JSON to stdout")
    args = parser.parse_args(argv)
    if args.seconds < 2 or args.seconds > 600:
        parser.error("--seconds must be between 2 and 600")
    if args.app is not None and not args.selftest:
        parser.error("--app can be used only with --selftest")

    recorded_at = datetime.now(timezone.utc)
    if args.selftest:
        if sys.platform != "darwin":
            parser.error("--selftest is supported only on macOS")
        stdout, return_code, started_ms = _launch_selftest(args.seconds, args.app)
        telemetry_path = args.telemetry or TELEMETRY_PATH
        try:
            events = parse_jsonl(telemetry_path, not_before_ms=started_ms)
        except OSError:
            events = []
    else:
        return_code = None
        started_ms = None
        telemetry_path = args.telemetry
        stdout = args.stdout.read_text(encoding="utf-8", errors="replace")
        try:
            events = parse_jsonl(telemetry_path) if telemetry_path else []
        except OSError:
            events = []

    try:
        metadata = collect_local_metadata()
    except RuntimeError:
        metadata = {"model": "未测", "os_version": "未测", "gpu": "未测", "display_model": "未测", "display_mode": "未测", "screenbridge_version": "unknown", "commit": "unknown"}
    report = build_report(stdout, events, metadata, recorded_at=recorded_at, return_code=return_code)
    errors = validate_report(report)
    if errors:
        print("invalid generated media report:\n- " + "\n- ".join(errors), file=sys.stderr)
        return 1

    rendered = json.dumps(report, ensure_ascii=False, indent=2) + "\n"
    if args.output:
        args.output.write_text(rendered, encoding="utf-8")
        print(f"wrote redacted media benchmark report: {args.output}", file=sys.stderr)
    else:
        sys.stdout.write(rendered)
    return return_code if args.selftest else 0


if __name__ == "__main__":
    raise SystemExit(main())
