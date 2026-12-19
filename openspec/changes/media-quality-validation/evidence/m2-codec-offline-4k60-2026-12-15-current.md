# M2 4k60 短时离屏 Codec 对照

记录时间：2026-12-14T23:16:58.775183+00:00。

本次比较本机 FFmpeg 的离屏编码/解码。**结果为 partial，任务 3.2 未完成**；不能作为 ScreenBridge 端到端、移动真机、网络或热稳定证据。

## 条件与可复跑方式

- 设备：Mac14,3 / Apple M2 / 8 逻辑核 / 16 GiB；macOS 27.2.1 (26B131)。
- 工具：ffmpeg version 8.1.1 Copyright (c) 2000-2026 the FFmpeg developers；代码基线 abc37f2（工作树包含当前改动）。不安装或打包这些依赖。
- 输入：FFmpeg testsrc2、3840×2160、60 fps、120 帧/2秒、YUV420P；同一原始输入用于全部编码。它不代表文字桌面、游戏或真实屏幕内容。
- 输入 SHA-256：`b865f4a0213ba6f1bee83f8c5e45b544dcd41b856576bcfe6f7ebc8a79e4e698`。
- 请求码率 40 Mbit/s CBR、GOP 120、B帧 0；codec顺序 h264, hevc, av1，1 轮；无预热、不实时限速、网络 none。短片实际码率与请求值分别报告。
- H.264/HEVC 编码：VideoToolbox 硬件路径、`-allow_sw 0 -require_sw 0 -realtime 1 -constant_bit_rate 1`，禁止软件回退；内部硬件 preset 未公开。解码显式使用 VideoToolbox、检查选中的硬件帧格式并下载为 YUV420P，但未查询 decoder 的 UsingHardwareAcceleratedVideoDecoder 属性。
- AV1：SVT 请求 preset 13，`lp=2:pred-struct=1:lookahead=0:rc=2`，min/max/buffer 均为目标码率；实际 preset/模式从该次日志白名单提取，见下表。软件解码 libdav1d，threads=2。
- 临时合成媒体退出时清理；产物不含帧、桌面、原始日志、设备序列号、主机名、地址或本机路径。

```sh
python3 tools/codec_offline_probe.py --profile 4k60 --rounds 1 --codecs h264 hevc av1 --output /tmp/codec-probe.json --markdown /tmp/codec-probe.md
```

工具仅显式调用运行，不被普通会话导入。它使用独立离屏 schema，避免把离线结果塞进 session 媒体报告。

## 1 轮实测

下表为各轮数值的中位数，括号为最小–最大；未把多轮汇总当作逐帧分位数。所有轮次都必须编码 120 包并解码 120 帧，否则工具失败。首包、CPU 和吞吐均包含进程与 I/O 开销，解释见后文。

| Codec / 路径 | 实际 payload Mbit/s | PSNR dB | SSIM All | 启动→首编码包 ms | 编码吞吐 fps | 解码含下载/写盘吞吐 fps |
|---|---:|---:|---:|---:|---:|---:|
| h264 / 硬件 | 40.83 (40.83–40.83) | 41.83 (41.83–41.83) | 0.992698 (0.992698–0.992698) | 398.51 (398.51–398.51) | 43.75 (43.75–43.75) | 2.23 (2.23–2.23) |
| hevc / 硬件 | 40.62 (40.62–40.62) | 41.78 (41.78–41.78) | 0.993483 (0.993483–0.993483) | 316.07 (316.07–316.07) | 62.00 (62.00–62.00) | 2.16 (2.16–2.16) |
| av1 / 软件 | 42.60 (42.60–42.60) | 39.84 (39.84–39.84) | 0.987811 (0.987811–0.987811) | 522.66 (522.66–522.66) | 35.16 (35.16–35.16) | 2.88 (2.88–2.88) |

| Codec | 编码总墙钟 s | 编码 CPU % | 编码峰值 RSS MiB | 解码总墙钟 s | 解码 CPU % | 解码峰值 RSS MiB |
|---|---:|---:|---:|---:|---:|---:|
| h264 | 2.74 (2.74–2.74) | 32.31 (32.31–32.31) | 396.38 (396.38–396.38) | 53.80 (53.80–53.80) | 2.78 (2.78–2.78) | 448.38 (448.38–448.38) |
| hevc | 1.94 (1.94–1.94) | 49.68 (49.68–49.68) | 409.14 (409.14–409.14) | 55.60 (55.60–55.60) | 2.75 (2.75–2.75) | 592.34 (592.34–592.34) |
| av1 | 3.41 (3.41–3.41) | 151.78 (151.78–151.78) | 478.67 (478.67–478.67) | 41.70 (41.70–41.70) | 5.12 (5.12–5.12) | 329.20 (329.20–329.20) |

| AV1 轮次 | SVT 版本 | 实际 preset | 实际 prediction structure | 实际 rate control |
|---|---|---:|---|---|
| 1 | 4.1.0 | 11 | low delay | CBR |

SVT 实际告警：

- low delay 模式关闭 TPL。
- 上游提示该 M10+ preset 用于自动化工具，可能有视觉瑕疵。
- 请求 preset 13 被映射为 11。
- 请求的 maxrate 因 TPL 关闭而被忽略；实际 max bit rate=0。

## 指标解释与未测项

启动→首编码包从启动子进程前计时到读到首个 flush 的 framecrc 行；包含 FFmpeg/codec 初始化、输入读入、tee 和进程管道开销。它不是单帧编码延迟，也不是首帧显示时间。

编码吞吐为 120/总墙钟，含输入读盘及双 tee；解码吞吐含启动、硬件帧下载（适用时）、像素转换、debug 日志生成/读取和 120 帧原始 YUV 写盘。该测量不能据此判断纯解码速度；两者都不是实时会话 FPS。CPU 来自 wait4 user+system / 墙钟，100% 为一个逻辑核；RSS 仅含该 FFmpeg 子进程，未纳入系统 media 服务，不能推导整个硬件路径的资源消耗或功耗。

PSNR/SSIM 对齐同一 120 帧 YUV420P reference，使用 FFmpeg 汇总值。这里只测一个请求码率和极短合成片；实现的实际码率可能不同，不提供等质量收益、码率节省或完整率失真结论。AV1 与 H.264/HEVC 的硬件/软件执行路径也不同。

- `per_frame_encode_latency_ms`：`unmeasured`，未在平台 encoder submit/output 边界打点；总墙钟/帧数不是逐帧延迟。
- `per_frame_decode_latency_ms`：`unmeasured`，测量含下载、写盘和启动；吞吐不能推导逐帧解码延迟。
- `first_frame_display_ms`：`unmeasured`，本次无 viewer 或显示。
- `e2e_p50_p95_ms`：`unmeasured`，本次无采集、网络或物理显示路径。
- `gpu_percent`：`unmeasured`，未运行 GPU 采样器。
- `power_watts`：`unmeasured`，未运行功耗采样器；CPU/RSS 不能推导功耗。
- `thermal_state`：`unmeasured`，2秒内容不支持持续热稳定结论。
- `pss_mib`：`unmeasured`，wait4 仅提供 RSS，不提供 PSS。
- `target_device_compatibility`：`unmeasured`，未测试 Windows/Android/iOS、M3+ 或具 AV1 硬编的目标端。
- `videotoolbox_decoder_hardware_flag`：`unmeasured`，已确认 VideoToolbox 硬件帧格式，但本次未查询 UsingHardwareAcceleratedVideoDecoder 属性。

## 当前决策

运行时 AV1 维持 no-go / 等待目标设备证据：不增加协议值、默认 codec、软件依赖或打包项。本次补齐本机离屏对照的可复跑证据；仍需目标硬件 AV1 编解码、相同网络/实际内容、逐帧延迟、GPU/功耗和跨端互通数据，任务 3.2 保持未勾选。
