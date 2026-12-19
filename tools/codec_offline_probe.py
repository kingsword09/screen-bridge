#!/usr/bin/env python3
"""显式运行短时 FFmpeg 离屏 codec 对照；不录屏、不启动 ScreenBridge。"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import re
import selectors
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
WIDTH, HEIGHT, FPS, FRAMES, BITRATE = 1280, 720, 30, 60, 4_000_000
CODECS = ("h264", "hevc", "av1")
PROFILES = {
    "720p30": {"width": WIDTH, "height": HEIGHT, "fps": FPS, "frames": FRAMES,
               "bitrate": BITRATE, "label": "1280×720@30"},
    "4k60": {"width": 3840, "height": 2160, "fps": 60, "frames": 120,
             "bitrate": 40_000_000, "label": "3840×2160@60"},
}
SVT_PARAMS = "lp=2:pred-struct=1:lookahead=0:rc=2"
ENCODERS = {"h264": "h264_videotoolbox", "hevc": "hevc_videotoolbox", "av1": "libsvtav1"}
FORMATS = {"h264": "h264", "hevc": "hevc", "av1": "ivf"}


def default_rounds(profile_name: str) -> int:
    if profile_name not in PROFILES:
        raise ValueError("未知离屏 profile")
    return 1 if profile_name == "4k60" else 3


def measured(value: Any, unit: str, source: str) -> dict[str, Any]:
    return {"status": "measured", "value": value, "unit": unit, "source": source}


def unmeasured(reason: str) -> dict[str, str]:
    return {"status": "unmeasured", "reason": reason}


def process(command: list[str], timeout: float = 60) -> dict[str, Any]:
    """逐行观测 stdout，并用 wait4 获取本次子进程 CPU/RSS；不输出原始日志。"""
    start = time.monotonic()
    child = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, bufsize=0)
    packets: list[tuple[float, int]] = []
    output = {"stdout": bytearray(), "stderr": bytearray()}
    pending = b""
    with selectors.DefaultSelector() as selector:
        selector.register(child.stdout, selectors.EVENT_READ, "stdout")
        selector.register(child.stderr, selectors.EVENT_READ, "stderr")
        try:
            while selector.get_map():
                if time.monotonic() - start > timeout:
                    raise TimeoutError("离屏子进程超过 60 秒；已停止，不保留视频或原始日志")
                for key, _ in selector.select(timeout=0.1):
                    chunk = os.read(key.fd, 65536)
                    observed_ms = (time.monotonic() - start) * 1000
                    if not chunk:
                        selector.unregister(key.fileobj)
                        continue
                    output[key.data].extend(chunk)
                    if key.data == "stdout":
                        pending += chunk
                        while b"\n" in pending:
                            line, pending = pending.split(b"\n", 1)
                            packet = re.fullmatch(rb"\s*\d+,\s*-?\d+,\s*-?\d+,\s*\d+,\s*(\d+),.*", line)
                            if packet:
                                packets.append((observed_ms, int(packet.group(1))))
        finally:
            # Popen.poll()/wait() would reap the child before wait4 can return its rusage.
            if selector.get_map():
                child.kill()
            _, status, usage = os.wait4(child.pid, 0)
            child.returncode = os.waitstatus_to_exitcode(status)
            child.stdout.close()
            child.stderr.close()
    wall = time.monotonic() - start
    if child.returncode:
        # Error text can contain local paths. Keep it transient; callers report only this label.
        raise RuntimeError(f"子进程失败（exit {child.returncode}）；未保存原始日志")
    return {
        "stdout": output["stdout"].decode(errors="replace"),
        "stderr": output["stderr"].decode(errors="replace"),
        "wall_seconds": wall,
        "user_seconds": usage.ru_utime,
        "system_seconds": usage.ru_stime,
        "cpu_percent_one_core": (usage.ru_utime + usage.ru_stime) / wall * 100,
        "peak_rss_mib": usage.ru_maxrss / (1024 * 1024),  # macOS wait4 reports bytes.
        "packets": packets,
    }


def raw_input(path: Path, profile: dict[str, Any] | None = None) -> list[str]:
    profile = profile or PROFILES["720p30"]
    return ["-f", "rawvideo", "-pixel_format", "yuv420p", "-video_size",
            f"{profile['width']}x{profile['height']}", "-framerate", str(profile["fps"]), "-i", str(path)]


def encoder_options(codec: str, bitrate: int = BITRATE, frames: int = FRAMES) -> list[str]:
    common = ["-c:v", ENCODERS[codec], "-b:v", str(bitrate), "-g", str(frames), "-bf", "0",
              "-pix_fmt", "yuv420p"]
    if codec == "av1":
        return common + ["-minrate", str(bitrate), "-maxrate", str(bitrate),
                         "-bufsize", str(bitrate), "-preset", "13", "-svtav1-params", SVT_PARAMS]
    return common + ["-allow_sw", "0", "-require_sw", "0", "-realtime", "1",
                     "-constant_bit_rate", "1"]


def observed_svt_config(log: str) -> dict[str, Any]:
    patterns = {
        "version": r"SVT-AV1 Encoder Lib v([^\s]+)",
        "preset": r"preset / tune / pred struct\s*:\s*(\d+)",
        "prediction_structure": r"preset / tune / pred struct\s*:\s*\d+\s*/\s*[^/\n]+/\s*([^\n]+)",
        "tune": r"preset / tune / pred struct\s*:\s*\d+\s*/\s*([^/\n]+)",
        "bit_depth": r"bit-depth / color format\s*:\s*(\d+)",
        "rate_control_mode": r"BRC mode / target bitrate \(kbps\)\s*:\s*([^/\n]+)",
        "gop_size": r"gop size / mini-gop size / key-frame type\s*:\s*(\d+)",
        "mini_gop_size": r"gop size / mini-gop size / key-frame type\s*:\s*\d+\s*/\s*(\d+)",
    }
    result = {}
    for name, pattern in patterns.items():
        match = re.search(pattern, log)
        result[name] = match.group(1).strip() if match else "unmeasured"
    if result["preset"] != "unmeasured":
        result["preset"] = int(result["preset"])
    if result["bit_depth"] != "unmeasured":
        result["bit_depth"] = int(result["bit_depth"])
    result["observed_warnings"] = [
        description for marker, description in (
            ("Preset M13 is mapped to M11", "请求 preset 13 被映射为 11"),
            ("Maximum bit rate only supported with tpl on", "请求的 maxrate 因 TPL 关闭而被忽略；实际 max bit rate=0"),
            ("Non-RTC M10+ are meant for automation tooling usage", "上游提示该 M10+ preset 用于自动化工具，可能有视觉瑕疵"),
            ("TPL is disabled in low delay applications", "low delay 模式关闭 TPL"),
        ) if marker in log
    ]
    return result


def quality_metrics(log: str, frames: int = FRAMES) -> dict[str, Any]:
    psnr = re.search(r"PSNR y:.*?average:([0-9.]+)", log)
    ssim = re.search(r"SSIM Y:.*?All:([0-9.]+)", log)
    if not psnr or not ssim:
        raise ValueError("缺少可解析的 PSNR/SSIM；不生成成功报告")
    return {
        "psnr_average_db": measured(float(psnr.group(1)), "dB", f"FFmpeg psnr，{frames} 帧 YUV420P 全分量 aggregate average"),
        "ssim_all": measured(float(ssim.group(1)), "ratio", f"FFmpeg ssim，{frames} 帧 YUV420P 全分量 All"),
    }


def resource_metrics(result: dict[str, Any], stage: str, frames: int = FRAMES) -> dict[str, Any]:
    source = f"Python monotonic + macOS wait4；{stage}，包含进程启动、初始化和文件 I/O"
    return {
        "wall_seconds": measured(result["wall_seconds"], "s", source),
        "throughput_fps": measured(frames / result["wall_seconds"], "frames/s", source + f"；{frames}/墙钟时长，非实时显示帧率"),
        "cpu_user_seconds": measured(result["user_seconds"], "s", source),
        "cpu_system_seconds": measured(result["system_seconds"], "s", source),
        "cpu_percent_one_core": measured(result["cpu_percent_one_core"], "%", source + "；100% 为一个逻辑核，允许 >100%"),
        "peak_rss_mib": measured(result["peak_rss_mib"], "MiB", source + "；仅该子进程的 ru_maxrss/1048576，不含系统 media 服务"),
    }


def run_round(ffmpeg: str, reference: Path, directory: Path, codec: str, round_id: int,
              profile: dict[str, Any] | None = None) -> dict[str, Any]:
    profile = profile or PROFILES["720p30"]
    width, height, fps, frames, bitrate = (profile[key] for key in ("width", "height", "fps", "frames", "bitrate"))
    encoded = directory / f"{codec}-{round_id}.{FORMATS[codec]}"
    decoded = directory / f"{codec}-{round_id}.yuv"
    base = [ffmpeg, "-hide_banner", "-nostdin", "-y"]
    # framecrc is a second tee sink observing the same encoded packets; flush every packet.
    tee = f"[f={FORMATS[codec]}]{encoded}|[f=framecrc:flush_packets=1]pipe:1"
    encoding = process(base + ["-loglevel", "info"] + raw_input(reference, profile) +
                       ["-map", "0:v:0", "-frames:v", str(frames)] + encoder_options(codec, bitrate, frames) + ["-f", "tee", tee])
    if len(encoding["packets"]) != frames:
        raise ValueError(f"编码包数不为 {frames}；不生成成功报告")
    options = (["-hwaccel", "videotoolbox", "-hwaccel_output_format", "videotoolbox_vld", "-c:v", codec]
               if codec != "av1" else ["-c:v", "libdav1d", "-threads", "2"])
    filters = "hwdownload,format=nv12,format=yuv420p" if codec != "av1" else "format=yuv420p"
    decoding = process(base + ["-loglevel", "debug"] + options + ["-r", str(fps), "-i", str(encoded), "-map", "0:v:0",
                       "-vf", filters, "-frames:v", str(frames), "-f", "rawvideo", str(decoded)])
    expected_size = width * height * 3 // 2 * frames
    if decoded.stat().st_size != expected_size:
        raise ValueError("解码帧数或像素格式不匹配；不生成成功报告")
    if codec != "av1" and "Format videotoolbox_vld chosen by get_format()" not in decoding["stderr"]:
        raise ValueError("未证明 VideoToolbox 硬解格式已被选择；不生成成功报告")
    quality = process(base + ["-loglevel", "info"] + raw_input(decoded, profile) + raw_input(reference, profile) +
                      ["-filter_complex", "[0:v]split=2[a][b];[1:v]split=2[c][d];[a][c]psnr[p];[b][d]ssim[s]",
                       "-map", "[p]", "-map", "[s]", "-f", "null", "-"])
    packet_bytes = sum(packet[1] for packet in encoding["packets"])
    output = {
        "round": round_id,
        "codec": codec,
        "encoder": ENCODERS[codec],
        "decoder": f"{codec}+VideoToolbox hwdownload" if codec != "av1" else "libdav1d (threads=2)",
        "encoder_arguments": encoder_options(codec, bitrate, frames),
        "actual_encoder_config": observed_svt_config(encoding["stderr"]) if codec == "av1" else {
            "hardware_required": True, "software_fallback_allowed": False,
            "realtime_hint": True, "constant_bit_rate_required": True, "b_frames_requested": 0,
            "internal_hardware_preset": unmeasured("FFmpeg/VideoToolbox 未公开本次硬件内部 preset"),
        },
        "decoder_arguments": options + ["-r", str(fps), "-vf", filters],
        "decoder_selection_evidence": {
            "selected_pixel_format": "videotoolbox_vld" if codec != "av1" else "yuv420p",
            "source": "FFmpeg get_format debug line" if codec != "av1" else "libdav1d explicit decoder + YUV output size",
        },
        "encoded_packet_count": measured(len(encoding["packets"]), "packets", "同次编码 tee framecrc 行计数"),
        "decoded_frame_count": measured(decoded.stat().st_size // (width * height * 3 // 2), "frames", "YUV420P 解码输出字节数/每帧字节数"),
        "packet_payload_bitrate_mbps": measured(packet_bytes * 8 / (frames / fps) / 1e6, "Mbit/s", f"同次编码 framecrc packet size 求和/{frames / fps:g}秒；不含容器开销"),
        "file_bitrate_mbps": measured(encoded.stat().st_size * 8 / (frames / fps) / 1e6, "Mbit/s", f"编码文件字节数/{frames / fps:g}秒；AV1 含 IVF header"),
        "process_start_to_first_encoded_packet_ms": measured(encoding["packets"][0][0], "ms", "启动 Popen 前 monotonic→读到首个 framecrc packet 行；包含启动、初始化、输入读入、tee 和管道观测开销"),
        "encode_process": resource_metrics(encoding, "编码 + 双 tee sink", frames),
        "decode_process": resource_metrics(decoding, "解码 + 硬件帧下载（如适用）+ YUV 写盘", frames),
        "quality": quality_metrics(quality["stderr"], frames),
        "encoded_file_sha256": sha256_file(encoded),
    }
    if codec == "av1":
        actual = output["actual_encoder_config"]
        if actual["prediction_structure"].lower() != "low delay" or actual["rate_control_mode"] != "CBR":
            raise ValueError("AV1 未确认 Low Delay/CBR；不生成成功报告")
    encoded.unlink()
    decoded.unlink()
    return output


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def local_value(command: list[str]) -> str:
    return subprocess.check_output(command, text=True, timeout=10).strip()


def report(ffmpeg: str, rounds: int, profile_name: str = "720p30",
           codecs: tuple[str, ...] = CODECS) -> dict[str, Any]:
    if sys.platform != "darwin":
        raise RuntimeError("当前工具仅支持 macOS：VideoToolbox 与 wait4 RSS 单位按 macOS 定义")
    if profile_name not in PROFILES:
        raise ValueError("未知离屏 profile")
    if not codecs or len(set(codecs)) != len(codecs) or any(codec not in CODECS for codec in codecs):
        raise ValueError("codec 列表为空、重复或包含未知项")
    profile = PROFILES[profile_name]
    with tempfile.TemporaryDirectory(prefix="screenbridge-codec-offline-") as temporary:
        directory = Path(temporary)
        reference = directory / "synthetic.yuv"
        process([ffmpeg, "-hide_banner", "-nostdin", "-y", "-loglevel", "error", "-f", "lavfi", "-i",
                 f"testsrc2=size={profile['width']}x{profile['height']}:rate={profile['fps']}",
                 "-frames:v", str(profile["frames"]), "-pix_fmt", "yuv420p",
                 "-f", "rawvideo", str(reference)])
        source_hash = sha256_file(reference)
        runs = [run_round(ffmpeg, reference, directory, codec, number, profile)
                for number in range(1, rounds + 1) for codec in codecs]
    return {
        "schema": "screenbridge.codec-offline-probe",
        "schema_version": "1.0",
        "recorded_at_utc": datetime.now(timezone.utc).isoformat(),
        "scope": f"单机 FFmpeg {profile['label']} 短时合成内容离屏编码/解码；不是 ScreenBridge、真实屏幕、网络或物理显示测试",
        "outcome": "partial",
        "environment": {
            "model": local_value(["sysctl", "-n", "hw.model"]),
            "cpu": local_value(["sysctl", "-n", "machdep.cpu.brand_string"]),
            "logical_cpus": int(local_value(["sysctl", "-n", "hw.logicalcpu"])),
            "memory_gib": int(local_value(["sysctl", "-n", "hw.memsize"])) / 2**30,
            "os_version": platform.mac_ver()[0],
            "os_build": local_value(["sw_vers", "-buildVersion"]),
            "ffmpeg": local_value([ffmpeg, "-version"]).splitlines()[0],
            "commit": local_value(["git", "-C", str(ROOT), "rev-parse", "--short", "HEAD"]),
            "network": "none",
        },
        "input": {"profile": profile_name, "generator": "FFmpeg testsrc2", "width_px": profile["width"],
                  "height_px": profile["height"], "fps": profile["fps"], "frames": profile["frames"],
                  "duration_seconds": profile["frames"] / profile["fps"],
                  "pixel_format": "yuv420p", "sha256": source_hash},
        "method": {"rounds": rounds, "codecs": list(codecs),
                   "execution": "顺序：按请求顺序逐codec运行；无预热，不按实时速度送入",
                   "target_bitrate_mbps": profile["bitrate"] / 1e6,
                   "rate_control": "所有编码器请求CBR，但短clip实际码率仍由实现决定，必须比较实际码率",
                   "quality": f"同一 {profile['frames']} 帧、同一 YUV420P reference，PSNR/SSIM；不作等质量或完整率失真曲线比较",
                   "temporary_media": "仅生成合成内容，退出时清理；JSON/Markdown 不保存帧数据、路径、地址或原始日志"},
        "runs": runs,
        "unmeasured": {
            name: unmeasured(reason) for name, reason in {
                "per_frame_encode_latency_ms": "未在平台 encoder submit/output 边界打点；总墙钟/帧数不是逐帧延迟",
                "per_frame_decode_latency_ms": "测量含下载、写盘和启动；吞吐不能推导逐帧解码延迟",
                "first_frame_display_ms": "本次无 viewer 或显示",
                "e2e_p50_p95_ms": "本次无采集、网络或物理显示路径",
                "gpu_percent": "未运行 GPU 采样器",
                "power_watts": "未运行功耗采样器；CPU/RSS 不能推导功耗",
                "thermal_state": "2秒内容不支持持续热稳定结论",
                "pss_mib": "wait4 仅提供 RSS，不提供 PSS",
                "target_device_compatibility": "未测试 Windows/Android/iOS、M3+ 或具 AV1 硬编的目标端",
                "videotoolbox_decoder_hardware_flag": "已确认 VideoToolbox 硬件帧格式，但本次未查询 UsingHardwareAcceleratedVideoDecoder 属性",
            }.items()
        },
        "decision": {"runtime_av1": "no-go-pending-target-device-evidence",
                     "reason": "本机软件 AV1 的离屏对照不能证明跨端低延迟/功耗收益；不添加运行时 AV1 或发行依赖",
                     "task_3_2_complete": False},
    }


def markdown(data: dict[str, Any]) -> str:
    env = data["environment"]
    codecs = data["method"]["codecs"]
    profile = data["input"]
    codec_details = []
    hardware_codecs = [codec for codec in ("h264", "hevc") if codec in codecs]
    if hardware_codecs:
        hardware_label = "/".join({"h264": "H.264", "hevc": "HEVC"}[codec] for codec in hardware_codecs)
        codec_details.append(f"- {hardware_label} 编码：VideoToolbox 硬件路径、`-allow_sw 0 -require_sw 0 -realtime 1 -constant_bit_rate 1`，禁止软件回退；内部硬件 preset 未公开。解码显式使用 VideoToolbox、检查选中的硬件帧格式并下载为 YUV420P，但未查询 decoder 的 UsingHardwareAcceleratedVideoDecoder 属性。")
    if "av1" in codecs:
        codec_details.append(f"- AV1：SVT 请求 preset 13，`{SVT_PARAMS}`，min/max/buffer 均为目标码率；实际 preset/模式从该次日志白名单提取，见下表。软件解码 libdav1d，threads=2。")
    lines = [f"# M2 {profile['profile']} 短时离屏 Codec 对照", "", f"记录时间：{data['recorded_at_utc']}。", "",
             "本次比较本机 FFmpeg 的离屏编码/解码。**结果为 partial，任务 3.2 未完成**；不能作为 ScreenBridge 端到端、移动真机、网络或热稳定证据。", "",
             "## 条件与可复跑方式", "",
             f"- 设备：{env['model']} / {env['cpu']} / {env['logical_cpus']} 逻辑核 / {env['memory_gib']:g} GiB；macOS {env['os_version']} ({env['os_build']})。",
             f"- 工具：{env['ffmpeg']}；代码基线 {env['commit']}（工作树包含当前改动）。不安装或打包这些依赖。",
             f"- 输入：FFmpeg testsrc2、{profile['width_px']}×{profile['height_px']}、{profile['fps']} fps、{profile['frames']} 帧/{profile['duration_seconds']:g}秒、YUV420P；同一原始输入用于全部编码。它不代表文字桌面、游戏或真实屏幕内容。",
             f"- 输入 SHA-256：`{data['input']['sha256']}`。",
             f"- 请求码率 {data['method']['target_bitrate_mbps']:g} Mbit/s CBR、GOP {profile['frames']}、B帧 0；codec顺序 {', '.join(codecs)}，{data['method']['rounds']} 轮；无预热、不实时限速、网络 none。短片实际码率与请求值分别报告。",
             *codec_details,
             "- 临时合成媒体退出时清理；产物不含帧、桌面、原始日志、设备序列号、主机名、地址或本机路径。", "",
             "```sh", f"python3 tools/codec_offline_probe.py --profile {profile['profile']} --rounds {data['method']['rounds']} --codecs {' '.join(codecs)} --output /tmp/codec-probe.json --markdown /tmp/codec-probe.md", "```", "",
             "工具仅显式调用运行，不被普通会话导入。它使用独立离屏 schema，避免把离线结果塞进 session 媒体报告。", "",
             f"## {data['method']['rounds']} 轮实测", "",
             f"下表为各轮数值的中位数，括号为最小–最大；未把多轮汇总当作逐帧分位数。所有轮次都必须编码 {profile['frames']} 包并解码 {profile['frames']} 帧，否则工具失败。首包、CPU 和吞吐均包含进程与 I/O 开销，解释见后文。", "",
             "| Codec / 路径 | 实际 payload Mbit/s | PSNR dB | SSIM All | 启动→首编码包 ms | 编码吞吐 fps | 解码含下载/写盘吞吐 fps |",
             "|---|---:|---:|---:|---:|---:|---:|"]

    def values(runs: list[dict[str, Any]], *keys: str) -> str:
        found = []
        for run in runs:
            value = run
            for key in keys:
                value = value[key]
            found.append(value["value"])
        precision = 6 if keys[-1] == "ssim_all" else 2
        return f"{statistics.median(found):.{precision}f} ({min(found):.{precision}f}–{max(found):.{precision}f})"

    for codec in codecs:
        runs = [run for run in data["runs"] if run["codec"] == codec]
        lines.append(f"| {codec} / {'软件' if codec == 'av1' else '硬件'} | " + " | ".join([
            values(runs, "packet_payload_bitrate_mbps"), values(runs, "quality", "psnr_average_db"),
            values(runs, "quality", "ssim_all"), values(runs, "process_start_to_first_encoded_packet_ms"),
            values(runs, "encode_process", "throughput_fps"), values(runs, "decode_process", "throughput_fps"),
        ]) + " |")
    lines += ["", "| Codec | 编码总墙钟 s | 编码 CPU % | 编码峰值 RSS MiB | 解码总墙钟 s | 解码 CPU % | 解码峰值 RSS MiB |",
              "|---|---:|---:|---:|---:|---:|---:|"]
    for codec in codecs:
        runs = [run for run in data["runs"] if run["codec"] == codec]
        lines.append(f"| {codec} | " + " | ".join(values(runs, phase, field) for phase in ("encode_process", "decode_process")
                     for field in ("wall_seconds", "cpu_percent_one_core", "peak_rss_mib")) + " |")
    if "av1" in codecs:
        lines += ["", "| AV1 轮次 | SVT 版本 | 实际 preset | 实际 prediction structure | 实际 rate control |",
                  "|---|---|---:|---|---|"]
        for run in data["runs"]:
            if run["codec"] == "av1":
                config = run["actual_encoder_config"]
                lines.append(f"| {run['round']} | {config['version']} | {config['preset']} | {config['prediction_structure']} | {config['rate_control_mode']} |")
        warning_messages = sorted({warning for run in data["runs"] if run["codec"] == "av1"
                                   for warning in run["actual_encoder_config"]["observed_warnings"]})
        lines += ["", "SVT 实际告警：", ""]
        lines.extend(f"- {warning}。" for warning in warning_messages)
    lines += ["", "## 指标解释与未测项", "",
              "启动→首编码包从启动子进程前计时到读到首个 flush 的 framecrc 行；包含 FFmpeg/codec 初始化、输入读入、tee 和进程管道开销。它不是单帧编码延迟，也不是首帧显示时间。", "",
              f"编码吞吐为 {profile['frames']}/总墙钟，含输入读盘及双 tee；解码吞吐含启动、硬件帧下载（适用时）、像素转换、debug 日志生成/读取和 {profile['frames']} 帧原始 YUV 写盘。该测量不能据此判断纯解码速度；两者都不是实时会话 FPS。CPU 来自 wait4 user+system / 墙钟，100% 为一个逻辑核；RSS 仅含该 FFmpeg 子进程，未纳入系统 media 服务，不能推导整个硬件路径的资源消耗或功耗。", "",
              f"PSNR/SSIM 对齐同一 {profile['frames']} 帧 YUV420P reference，使用 FFmpeg 汇总值。这里只测一个请求码率和极短合成片；实现的实际码率可能不同，不提供等质量收益、码率节省或完整率失真结论。AV1 与 H.264/HEVC 的硬件/软件执行路径也不同。", ""]
    lines.extend(f"- `{name}`：`unmeasured`，{metric['reason']}。" for name, metric in data["unmeasured"].items())
    lines += ["", "## 当前决策", "",
              "运行时 AV1 维持 no-go / 等待目标设备证据：不增加协议值、默认 codec、软件依赖或打包项。本次补齐本机离屏对照的可复跑证据；仍需目标硬件 AV1 编解码、相同网络/实际内容、逐帧延迟、GPU/功耗和跨端互通数据，任务 3.2 保持未勾选。", ""]
    return "\n".join(lines)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rounds", type=int, choices=range(1, 4), help="顺序轮次 1–3；720p30默认3，4k60默认1")
    parser.add_argument("--profile", choices=PROFILES, default="720p30", help="离屏输入profile，默认720p30；4k60仅作本机硬件吞吐边界检查")
    parser.add_argument("--codecs", nargs="+", choices=CODECS, default=list(CODECS), help="要运行的codec，默认H.264/HEVC/AV1；顺序即执行顺序")
    parser.add_argument("--output", type=Path, required=True, help="脱敏 JSON 路径")
    parser.add_argument("--markdown", type=Path, required=True, help="中文 Markdown 路径")
    args = parser.parse_args()
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        parser.error("需要已安装的 FFmpeg；本工具不会安装依赖")
    try:
        data = report(ffmpeg, args.rounds or default_rounds(args.profile), args.profile, tuple(args.codecs))
    except (OSError, subprocess.SubprocessError, RuntimeError, ValueError, TimeoutError) as error:
        # Suppress command/path-containing details from external exceptions.
        print(f"离屏基准失败（{type(error).__name__}），未写入成功报告、未保留媒体。", file=sys.stderr)
        return 1
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.markdown.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    args.markdown.write_text(markdown(data), encoding="utf-8")
    print(f"已完成 {len(data['runs'])} 次短时离屏编码/解码；task 3.2 仍未完成。")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
