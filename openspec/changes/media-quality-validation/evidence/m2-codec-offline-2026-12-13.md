# M2 短时离屏 Codec 对照

记录时间：2026-12-12T18:34:31.545406+00:00。

本次只比较本机 FFmpeg 的硬件 H.264/HEVC 与软件 SVT-AV1 路径。**结果为 partial，任务 3.2 未完成**；不能作为 ScreenBridge 端到端、移动真机、4K/高刷或热稳定证据。

## 条件与可复跑方式

- 设备：Mac14,3 / Apple M2 / 8 逻辑核 / 16 GiB；macOS 27.2.1 (26B131)。
- 工具：ffmpeg version 8.1.1 Copyright (c) 2000-2026 the FFmpeg developers；代码基线 829ea1a（工作树包含当前改动）。不安装或打包这些依赖。
- 输入：FFmpeg testsrc2、1280×720、30 fps、60 帧/2秒、YUV420P；同一原始输入用于全部编码。它不代表文字桌面、游戏或真实屏幕内容。
- 输入 SHA-256：`eec459dae028bea200ffad211140419190b86c6a024c34fc589c16f8e970b7ca`。
- 请求码率 4 Mbit/s CBR、GOP 60、B帧 0；3 轮顺序 H.264→HEVC→AV1；无预热、不实时限速、网络 none。短片实际码率与请求值分别报告。
- H.264/HEVC 编码：`-allow_sw 0 -require_sw 0 -realtime 1 -constant_bit_rate 1`，禁止软件回退；内部硬件 preset 未公开。解码显式使用 VideoToolbox、检查选中的硬件帧格式并下载为 YUV420P，但未查询 decoder 的 UsingHardwareAcceleratedVideoDecoder 属性。
- AV1：SVT 请求 preset 13，`lp=2:pred-struct=1:lookahead=0:rc=2`，min/max/buffer 均 4 Mbit；实际 preset/模式从该次日志白名单提取，见下表。软件解码 libdav1d，threads=2。
- 临时合成媒体退出时清理；产物不含帧、桌面、原始日志、设备序列号、主机名、地址或本机路径。

```sh
python3 tools/codec_offline_probe.py --rounds 3 --output /tmp/codec-probe.json --markdown /tmp/codec-probe.md
```

工具仅显式调用运行，不被普通会话导入。它使用独立离屏 schema，避免把离线结果塞进 session 媒体报告。

## 三轮实测

下表为各轮数值的中位数，括号为最小–最大；未把三轮均值当作逐帧分位数。所有轮次都必须编码 60 包并解码 60 帧，否则工具失败。首包、CPU 和吞吐均包含进程与 I/O 开销，解释见后文。

| Codec / 路径 | 实际 payload Mbit/s | PSNR dB | SSIM All | 启动→首编码包 ms | 编码吞吐 fps | 解码含下载/写盘吞吐 fps |
|---|---:|---:|---:|---:|---:|---:|
| h264 / 硬件 | 4.04 (4.04–4.04) | 44.72 (44.72–44.72) | 0.996810 (0.996810–0.996810) | 204.48 (182.81–281.04) | 165.68 (126.44–177.43) | 21.84 (16.39–22.07) |
| hevc / 硬件 | 4.00 (4.00–4.00) | 46.12 (46.12–46.12) | 0.996961 (0.996961–0.996961) | 192.40 (182.77–197.56) | 164.69 (162.86–169.47) | 19.14 (17.13–19.91) |
| av1 / 软件 | 4.18 (4.18–4.18) | 39.38 (39.38–39.38) | 0.985258 (0.985258–0.985258) | 53.96 (52.52–71.73) | 111.53 (96.10–124.14) | 19.64 (18.18–20.27) |

| Codec | 编码总墙钟 s | 编码 CPU % | 编码峰值 RSS MiB | 解码总墙钟 s | 解码 CPU % | 解码峰值 RSS MiB |
|---|---:|---:|---:|---:|---:|---:|
| h264 | 0.36 (0.34–0.47) | 34.40 (30.36–34.85) | 83.56 (79.66–90.31) | 2.75 (2.72–3.66) | 6.66 (5.07–6.98) | 89.98 (87.39–93.73) |
| hevc | 0.36 (0.35–0.37) | 32.59 (32.43–34.93) | 87.69 (84.97–90.42) | 3.13 (3.01–3.50) | 5.85 (5.08–5.98) | 99.12 (97.72–103.27) |
| av1 | 0.54 (0.48–0.62) | 124.54 (106.60–136.34) | 95.30 (92.62–96.62) | 3.05 (2.96–3.30) | 7.26 (6.99–9.57) | 64.11 (62.77–73.45) |

| AV1 轮次 | SVT 版本 | 实际 preset | 实际 prediction structure | 实际 rate control |
|---|---|---:|---|---|
| 1 | 4.1.0 | 11 | low delay | CBR |
| 2 | 4.1.0 | 11 | low delay | CBR |
| 3 | 4.1.0 | 11 | low delay | CBR |

SVT 实际告警：

- low delay 模式关闭 TPL。
- 上游提示该 M10+ preset 用于自动化工具，可能有视觉瑕疵。
- 请求 preset 13 被映射为 11。
- 请求的 maxrate 因 TPL 关闭而被忽略；实际 max bit rate=0。

## 指标解释与未测项

启动→首编码包从启动子进程前计时到读到首个 flush 的 framecrc 行；包含 FFmpeg/codec 初始化、输入读入、tee 和进程管道开销。它不是单帧编码延迟，也不是首帧显示时间。

编码吞吐为 60/总墙钟，含输入读盘及双 tee；解码吞吐含启动、硬件帧下载（适用时）、像素转换、debug 日志生成/读取和 60 帧原始 YUV 写盘。各轮波动较大，不能据此判断纯解码速度；两者都不是实时会话 FPS。CPU 来自 wait4 user+system / 墙钟，100% 为一个逻辑核；RSS 仅含该 FFmpeg 子进程，未纳入系统 media 服务，不能推导整个硬件路径的资源消耗或功耗。

PSNR/SSIM 对齐同一 60 帧 YUV420P reference，使用 FFmpeg 汇总值。这里只测一个请求码率和极短合成片；实现的实际码率可能不同，不提供等质量收益、码率节省或完整率失真结论。AV1 与 H.264/HEVC 的硬件/软件执行路径也不同。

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
