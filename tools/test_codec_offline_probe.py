"""离屏工具的计量边界、配置调整和失败路径回归。"""

import sys
import unittest
from pathlib import Path

import codec_offline_probe as probe


SVT_LOG = """
Svt[info]: SVT-AV1 Encoder Lib v4.1.0
Svt[warn]: Preset M13 is mapped to M11.
Svt[warn]: Maximum bit rate only supported with tpl on. max bit rate 0 is used instead.
Svt[warn]: TPL is disabled in low delay applications.
Svt[info]: SVT [config]: bit-depth / color format : 8 / YUV420
Svt[info]: SVT [config]: preset / tune / pred struct : 11 / PSNR / low delay
Svt[info]: SVT [config]: gop size / mini-gop size / key-frame type : 60 / 4 / key frame
Svt[info]: SVT [config]: BRC mode / target bitrate (kbps) : CBR / 4000
Svt[info]: private input /private/input.yuv address=192.0.2.1
"""


class CodecProbeTests(unittest.TestCase):
    def test_expensive_4k_profile_defaults_to_one_round(self):
        self.assertEqual(probe.default_rounds("4k60"), 1)
        self.assertEqual(probe.default_rounds("720p30"), 3)
        with self.assertRaises(ValueError):
            probe.default_rounds("8k120")

    def test_4k60_profile_uses_two_seconds_and_explicit_target_bitrate(self):
        profile = probe.PROFILES["4k60"]
        self.assertEqual((profile["width"], profile["height"], profile["fps"]), (3840, 2160, 60))
        self.assertEqual(profile["frames"] / profile["fps"], 2)
        self.assertEqual(profile["bitrate"], 40_000_000)
        args = probe.raw_input(Path("synthetic.yuv"), profile)
        self.assertEqual(args[args.index("-video_size") + 1], "3840x2160")
        self.assertEqual(args[args.index("-framerate") + 1], "60")

    def test_4k60_encoder_options_report_the_selected_gop_and_bitrate(self):
        options = probe.encoder_options("h264", 40_000_000, 120)
        self.assertEqual(options[options.index("-b:v") + 1], "40000000")
        self.assertEqual(options[options.index("-g") + 1], "120")

    def test_markdown_uses_the_report_profile_frame_count_and_codec_selection(self):
        metric = lambda value: {"status": "measured", "value": value, "unit": "test", "source": "fixture"}
        phase = {name: metric(value) for name, value in {
            "wall_seconds": 3.0, "cpu_percent_one_core": 25.0,
            "peak_rss_mib": 400.0, "throughput_fps": 40.0,
        }.items()}
        run = {
            "codec": "h264", "round": 1,
            "packet_payload_bitrate_mbps": metric(40.0),
            "quality": {"psnr_average_db": metric(41.0), "ssim_all": metric(0.99)},
            "process_start_to_first_encoded_packet_ms": metric(900.0),
            "encode_process": phase, "decode_process": phase,
        }
        data = {
            "recorded_at_utc": "2026-12-13T00:00:00+00:00",
            "environment": {"model": "Mac14,3", "cpu": "Apple M2", "logical_cpus": 8,
                            "memory_gib": 16, "os_version": "27.2.1", "os_build": "test",
                            "ffmpeg": "ffmpeg test", "commit": "abc123"},
            "input": {"profile": "4k60", "width_px": 3840, "height_px": 2160, "fps": 60,
                      "frames": 120, "duration_seconds": 2, "sha256": "a" * 64},
            "method": {"rounds": 1, "codecs": ["h264"], "target_bitrate_mbps": 40},
            "runs": [run], "unmeasured": {},
        }
        output = probe.markdown(data)
        self.assertIn("--profile 4k60 --rounds 1 --codecs h264", output)
        self.assertIn("## 1 轮实测", output)
        self.assertIn("120 帧/2秒", output)
        self.assertIn("编码吞吐为 120/总墙钟", output)
        self.assertIn("- H.264 编码", output)
        self.assertNotIn("HEVC 编码", output)
        self.assertNotIn("60 帧", output)

    def test_svt_observed_preset_and_mode_override_request(self):
        result = probe.observed_svt_config(SVT_LOG)
        self.assertEqual(result["preset"], 11)
        self.assertEqual(result["prediction_structure"], "low delay")
        self.assertEqual(result["tune"], "PSNR")
        self.assertEqual(result["rate_control_mode"], "CBR")
        self.assertEqual(result["mini_gop_size"], "4")
        self.assertTrue(any("maxrate" in warning for warning in result["observed_warnings"]))
        self.assertNotIn("/private", str(result))
        self.assertNotIn("192.0.2.1", str(result))

    def test_unknown_config_does_not_reuse_requested_preset(self):
        result = probe.observed_svt_config("changed log format")
        self.assertEqual(result["preset"], "unmeasured")
        self.assertEqual(result["prediction_structure"], "unmeasured")

    def test_quality_uses_aggregate_all_values(self):
        result = probe.quality_metrics(
            "PSNR y:35.0 u:38.0 v:39.0 average:36.25 min:31.0 max:40.0\n"
            "SSIM Y:0.98 (1.0) U:0.99 (2.0) V:0.99 (2.0) All:0.98234 (17.0)"
        )
        self.assertEqual(result["psnr_average_db"]["value"], 36.25)
        self.assertEqual(result["ssim_all"]["value"], 0.98234)

    def test_missing_quality_fails_instead_of_zero(self):
        with self.assertRaises(ValueError):
            probe.quality_metrics("PSNR y:35.0 average:36.25")

    def test_cpu_and_throughput_are_not_per_frame_latency(self):
        result = probe.resource_metrics({
            "wall_seconds": 2.0, "user_seconds": 3.0, "system_seconds": 0.5,
            "cpu_percent_one_core": 175.0, "peak_rss_mib": 128.0,
        }, "示例")
        self.assertEqual(result["throughput_fps"]["value"], 30.0)
        self.assertEqual(result["cpu_percent_one_core"]["value"], 175.0)
        self.assertIn("非实时显示帧率", result["throughput_fps"]["source"])
        self.assertNotIn("latency", str(result.keys()))

    @unittest.skipUnless(sys.platform == "darwin", "wait4 RSS 单位与工具平台限定为 macOS")
    def test_packet_observation_ignores_headers_and_tracks_bytes(self):
        result = probe.process([sys.executable, "-c",
                                "print('# framecrc'); print('0, 0, 0, 1, 123, 0xff'); print('0, 1, 1, 1, 456, 0xaa')"])
        self.assertEqual([size for _, size in result["packets"]], [123, 456])
        self.assertGreater(result["packets"][0][0], 0)
        self.assertLessEqual(result["packets"][0][0], result["wall_seconds"] * 1000)

    @unittest.skipUnless(sys.platform == "darwin", "wait4 平台限定为 macOS")
    def test_failed_child_does_not_expose_private_stderr(self):
        with self.assertRaises(RuntimeError) as raised:
            probe.process([sys.executable, "-c",
                           "import sys; print('/private/secret 192.0.2.1', file=sys.stderr); sys.exit(7)"])
        self.assertNotIn("/private", str(raised.exception))
        self.assertNotIn("192.0.2.1", str(raised.exception))

    @unittest.skipUnless(sys.platform == "darwin", "wait4 平台限定为 macOS")
    def test_timeout_terminates_child(self):
        with self.assertRaises(TimeoutError):
            probe.process([sys.executable, "-c", "import time; time.sleep(3)"], timeout=0.1)


if __name__ == "__main__":
    unittest.main()
