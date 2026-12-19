"""Tests for the opt-in self-test benchmark report wrapper."""

from __future__ import annotations

import json
import io
import subprocess
import tempfile
import unittest
from contextlib import redirect_stdout, redirect_stderr
from datetime import datetime, timezone
from pathlib import Path
from unittest.mock import patch

import media_benchmark
from media_benchmark import build_report, parse_jsonl, primary_session
from media_report import load_report, validate_report


ROOT = Path(__file__).resolve().parents[1]
SAMPLE = ROOT / "openspec/changes/media-quality-validation/samples/mac-selftest-4k60-v1.json"


def fixture_metadata() -> dict[str, str]:
    return {
        "model": "Mac14,3 / Apple M2",
        "os_version": "macOS 27.2.1",
        "gpu": "Apple GPU",
        "display_model": "DELL U2520DR",
        "display_mode": "3840x2160 @ 60 Hz",
        "screenbridge_version": "0.5.0",
        "commit": "829ea1a",
    }


def fixture_stdout() -> str:
    return """自测编码器请求：自动
screenbridge 本机自测：被控端和控制端都在这台 Mac 上，经 127.0.0.1:47910 连接（HEVC）
连接：1419 ms，3840×2160 @60 HEVC 20 Mbit/s，被控端「PRIVATE-HOST」
第一帧：33 ms，关键帧
画面：2 s 内 95 帧（桌面静止时帧少），2.3 Mbit/s，RTT 0.08 ms
延迟：4 个 500 ms 区间的中位数：采集→交给解码 12.9 ms（p95 14.6）
失败 1 项（共 22 项），详细日志 at 192.168.1.22
"""


def fixture_events() -> list[dict[str, object]]:
    return [
        {
            "event": "session_start", "ts_ms": 1000, "width": 3840, "height": 2160,
            "codec": "HEVC", "target_fps": 60, "target_kbps": 20000,
            "negotiated_fps": 60, "negotiated_kbps": 20000,
            "peer": "private-host-name", "peer_ip": "192.168.1.22",
        },
        {
            "event": "interval", "ts_ms": 1500,
            "host": {"cap_fps": 58, "enc_fps": 56, "encode_avg_us": 12500, "encode_p95_us": 14000, "send_kbps": 16000, "enc_dropped": 0, "enc_superseded": 2},
        },
        {
            "event": "interval", "ts_ms": 2000,
            "host": {"cap_fps": 60, "enc_fps": 60, "encode_avg_us": 11500, "encode_p95_us": 13000, "send_kbps": 18000, "enc_dropped": 1, "enc_superseded": 0},
        },
        {"event": "stream_resize", "ts_ms": 2200, "width": 1280, "height": 720, "reason": "window"},
        {
            "event": "interval", "ts_ms": 2500,
            "host": {"cap_fps": 30, "enc_fps": 30, "encode_avg_us": 9000, "send_kbps": 5000, "enc_dropped": 0},
        },
        {"event": "session_end", "ts_ms": 3000, "reason": "private reason"},
    ]


class MediaBenchmarkTests(unittest.TestCase):
    def test_converts_observed_selftest_fields_with_units_and_keeps_unknown_metrics_unmeasured(self) -> None:
        report = build_report(
            fixture_stdout(), fixture_events(), fixture_metadata(),
            recorded_at=datetime(2026, 12, 12, tzinfo=timezone.utc), return_code=1,
        )
        errors = validate_report(report)
        self.assertEqual(errors, [])
        self.assertEqual(report["outcome"]["status"], "fail")
        self.assertEqual(report["stream"]["requested"]["width_px"], "native")
        self.assertEqual(report["stream"]["requested"]["codec"], "auto")
        self.assertEqual(report["stream"]["negotiated"]["value"]["width_px"], 3840)
        self.assertEqual(report["measurements"]["capture_fps"]["unit"], "fps")
        self.assertEqual(report["measurements"]["encode_time_ms"]["unit"], "ms")
        self.assertEqual(report["measurements"]["dropped_frames_encoder"]["value"], 1)
        self.assertEqual(report["measurements"]["dropped_frames_display"]["status"], "unmeasured")
        self.assertEqual(report["measurements"]["encoded_frames"]["status"], "unmeasured")
        self.assertEqual(report["measurements"]["e2e_p95_ms"]["status"], "unmeasured")
        self.assertEqual(report["measurements"]["interval_e2e_summary_ms"]["value"]["median_interval_mean_ms"], 12.9)

    def test_requested_codec_never_defaults_to_the_negotiated_codec(self) -> None:
        stdout = fixture_stdout().replace("自测编码器请求：自动\n", "")
        report = build_report(stdout, fixture_events(), fixture_metadata(), return_code=1)
        self.assertEqual(report["stream"]["negotiated"]["value"]["codec"], "HEVC")
        self.assertEqual(report["stream"]["requested"]["codec"], "unmeasured")
        explicit = build_report(
            stdout.replace("screenbridge 本机自测", "自测编码器请求：H.264\nscreenbridge 本机自测"),
            fixture_events(), fixture_metadata(), return_code=1,
        )
        self.assertEqual(explicit["stream"]["requested"]["codec"], "H.264")
        explicit_hevc = build_report(
            stdout.replace("screenbridge 本机自测", "自测编码器请求：HEVC\nscreenbridge 本机自测"),
            fixture_events(), fixture_metadata(), return_code=1,
        )
        self.assertEqual(explicit_hevc["stream"]["requested"]["codec"], "HEVC")

    def test_partial_negotiation_and_444_codec_are_reported_without_guessing(self) -> None:
        events = fixture_events()
        events[0] = {"event": "session_start", "ts_ms": 1000, "codec": "HEVC", "chroma_444": True}
        partial = build_report(fixture_stdout(), events, fixture_metadata(), return_code=1)
        self.assertEqual(partial["stream"]["negotiated"]["status"], "unmeasured")
        self.assertEqual(partial["host"]["codec"], "HEVC_444")

        events[0] = {
            "event": "session_start", "ts_ms": 1000, "width": 3840, "height": 2160,
            "codec": "HEVC_444", "chroma_444": True, "negotiated_fps": 60,
        }
        complete = build_report(fixture_stdout(), events, fixture_metadata(), return_code=1)
        self.assertEqual(complete["stream"]["negotiated"]["status"], "measured")
        self.assertEqual(complete["stream"]["negotiated"]["value"]["codec"], "HEVC_444")

    def test_sensitive_peer_hostname_and_ip_from_raw_inputs_never_enter_report(self) -> None:
        report = build_report(
            fixture_stdout(), fixture_events(), fixture_metadata(),
            recorded_at=datetime(2026, 12, 12, tzinfo=timezone.utc), return_code=1,
        )
        serialized = json.dumps(report)
        for private in ("PRIVATE-HOST", "192.168.1.22", "private-host-name", "47910", "private reason"):
            self.assertNotIn(private, serialized)

    def test_only_stable_profile_intervals_are_used_before_resize(self) -> None:
        start, intervals, end = primary_session(fixture_events())
        self.assertIsNotNone(start)
        self.assertEqual(len(intervals), 2)
        self.assertEqual(end["ts_ms"], 3000)
        report = build_report(fixture_stdout(), fixture_events(), fixture_metadata(), return_code=1)
        self.assertEqual(report["measurements"]["capture_fps"]["value"], 59)
        self.assertEqual(report["measurements"]["session_duration_seconds"]["value"], 2)

    def test_missing_fresh_session_telemetry_does_not_reuse_other_sessions_or_guess(self) -> None:
        events = [
            {"event": "session_start", "ts_ms": 100},
            {"event": "session_end", "ts_ms": 200},
            {"event": "session_start", "ts_ms": 300},
        ]
        _, intervals, _ = primary_session(events)
        self.assertEqual(intervals, [])
        report = build_report("跳过：缺少录屏权限", fixture_events(), fixture_metadata(), return_code=2)
        self.assertEqual(report["outcome"]["status"], "skipped")
        self.assertEqual(report["stream"]["negotiated"]["status"], "unmeasured")
        self.assertEqual(report["measurements"]["capture_fps"]["status"], "unmeasured")
        self.assertEqual(report["measurements"]["time_to_first_frame_received_ms"]["status"], "unmeasured")

    def test_app_override_only_sets_existing_bundle_path_for_selftest_script(self) -> None:
        with patch.object(
            media_benchmark.subprocess,
            "run",
            return_value=subprocess.CompletedProcess(["selftest"], 2, "skipped", ""),
        ) as run:
            stdout, exit_code, _ = media_benchmark._launch_selftest(3, Path("/Applications/ScreenBridge.app"))
        self.assertEqual((stdout, exit_code), ("skipped", 2))
        command = run.call_args.args[0]
        env = run.call_args.kwargs["env"]
        self.assertEqual(command[0], str(media_benchmark.SELFTEST_SCRIPT))
        self.assertNotIn("package-mac", " ".join(command))
        self.assertNotIn("codesign", " ".join(command))
        self.assertEqual(env["SCREENBRIDGE_APP"], "/Applications/ScreenBridge.app")

    def test_primary_session_ignores_failed_auth_and_selects_first_media_session(self) -> None:
        events = [
            {"event": "session_start", "ts_ms": 100, "codec": "HEVC", "peer": "private"},
            {"event": "session_end", "ts_ms": 110},
            {"event": "session_start", "ts_ms": 200, "codec": "HEVC", "peer": "also private"},
            {"event": "interval", "ts_ms": 700, "host": {"cap_fps": 60}},
            {"event": "session_end", "ts_ms": 800},
        ]
        start, intervals, end = primary_session(events)
        self.assertEqual(start["ts_ms"], 200)
        self.assertEqual(len(intervals), 1)
        self.assertEqual(end["ts_ms"], 800)

    def test_generated_output_round_trips_through_the_existing_parser(self) -> None:
        report = build_report(fixture_stdout(), fixture_events(), fixture_metadata(), return_code=1)
        target = ROOT / "target/media-benchmark-test-report.json"
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
        try:
            parsed = load_report(target)
        finally:
            target.unlink(missing_ok=True)
        self.assertEqual(parsed["schema_version"], "1.0")
        self.assertEqual(parsed["measurements"]["network_rtt_ms"]["value"], 0.08)

    def test_jsonl_parser_can_scope_events_to_a_fresh_run_start(self) -> None:
        target = ROOT / "target/media-benchmark-test-telemetry.jsonl"
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(
            '{"event":"session_start","ts_ms":100}\n'
            '{"event":"session_start","ts_ms":200}\n',
            encoding="utf-8",
        )
        try:
            self.assertEqual([event["ts_ms"] for event in parse_jsonl(target, not_before_ms=150)], [200])
        finally:
            target.unlink(missing_ok=True)

    def test_skipped_selftest_still_writes_a_machine_report_and_preserves_exit_code(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            output_path = Path(directory) / "skipped-report.json"
            stdout = io.StringIO()
            stderr = io.StringIO()
            with (
                patch.object(media_benchmark.sys, "platform", "darwin"),
                patch.object(media_benchmark, "_launch_selftest", return_value=("跳过：缺少系统录屏授权", 2, 1000)) as launch,
                patch.object(media_benchmark, "parse_jsonl", return_value=[]),
                patch.object(media_benchmark, "collect_local_metadata", return_value=fixture_metadata()),
                redirect_stdout(stdout),
                redirect_stderr(stderr),
            ):
                exit_code = media_benchmark.main([
                    "--selftest", "--app", "/Applications/ScreenBridge.app", "--output", str(output_path)
                ])
            report = load_report(output_path)
            launch.assert_called_once_with(5, Path("/Applications/ScreenBridge.app"))
            self.assertEqual(exit_code, 2)
            self.assertEqual(report["outcome"]["status"], "skipped")
            self.assertEqual(report["stream"]["negotiated"]["status"], "unmeasured")
            self.assertEqual(stdout.getvalue(), "")
            self.assertIn("wrote redacted media benchmark report", stderr.getvalue())

    def test_missing_bundle_skip_is_specific_and_does_not_expose_path(self) -> None:
        output = "no ScreenBridge executable in the selected app bundle: /private/user/secret.app"
        report = build_report(output, [], fixture_metadata(), return_code=2)
        reason = report["outcome"]["reason"]
        self.assertIn("bundle 不可用", reason)
        self.assertIn("程序未启动", reason)
        self.assertIn("未捕获屏幕", reason)
        self.assertIn("未复用旧 telemetry", reason)
        self.assertNotIn("/private/user", reason)
        self.assertTrue(all(m["status"] == "unmeasured" for m in report["measurements"].values()))


if __name__ == "__main__":
    unittest.main()
