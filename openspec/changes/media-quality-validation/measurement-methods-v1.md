# 统一媒体测量方法 v1.0

本文将仓库已有观测映射到 [统一测量报告 schema](measurement-report-v1.schema.json)。它定义如何解释已有计数器，不增加运行时采样、不写机器报告，也不改变普通连接。

## 已有观测与可证明范围

| 来源 | 已观测字段 | 语义与限制 |
|---|---|---|
| `host/Sources/ScreenBridgeMac/SelfTest.swift` | 请求/协商分辨率、FPS、codec、目标码率、首个完整帧到达时间、接收帧/字节、解码成功/错误、HEVC 4:4:4 解码样本、500 ms telemetry 区间汇总 | `Probe.firstFrameUs` 在 `onFrame` 收到完整帧时记录，代表首帧接收时间，不代表首帧解码或显示。summary 的延迟值是多个 500 ms 区间统计值的中位数；`e2e_avg_us` 的区间中位数不是整场逐帧 p50，`e2e_p95_us` 的区间 p95 中位数也不是整场逐帧 p95。SelfTest 是同机 `127.0.0.1` loopback；脱敏报告只写连接路径类别，不写该地址、主机名、密码或桌面内容。SelfTest 文件连接/剪贴板用例失败会使整次命令失败，已有媒体观测仍只能作为局部工具验证。 |
| `crates/core/src/headless.rs` 和 `crates/core/src/net.rs` | 每秒接收帧/字节、流量、采集到收齐的区间均值、该秒最大端到端值、RTT、NACK、网络/解码丢帧、关键帧请求；总接收帧/关键帧 | headless 将收到的完整帧计为 rendered，但没有图形 present/实际屏幕显示，不能将该计数标为已显示帧。打印的 fps 是接收帧数除以墙钟区间，不是目标 fps。`latency_max_ms` 是该区间记录的最大值，不能改名为 p95。`--dump` 保存实际视频 elementary stream，可能包含屏幕内容；该文件不是可提交报告。 |
| `client/src/win/mod.rs`、`client/src/win/window.rs` 与 `crates/core/src/net.rs` | Windows viewer 的每秒 frames/bytes、rendered、端到端平均/最大、网络/队列/解码/present 平均、RTT、丢帧、NACK 和关键帧请求；另有 first-decode / first-present frame-id 日志 | `rendered` 是 renderer draw 成功后的计数。first-decode 与 first-present crumb 只记帧 ID，不记录从连接开始的耗时。`decode_avg_ms`、`present_avg_ms` 是区间平均值；`latency_max_ms` 是最大值而非 p95。当前聚合统计没有直接报告整场逐帧 p50/p95。 |
| `client/src/host/session.rs`、`client/src/host/encoder.rs`、`client/src/host/nvenc.rs`、`client/src/host/udp.rs` | Windows host 每 5 s 的 capture fps、encode fps/平均 encode ms、keyframes、capture-to-send 平均、发送 Mbit/s、重传与 target bitrate | encode 时延是累计耗时/帧数；日志窗口 fps 由帧计数/实际窗口时长得到。没有统一的主机 CPU/GPU/内存/功耗/热状态测量。viewer 的 UDP telemetry 提供 RTT min/p95、网络丢帧和 packet expected/missing，但不能代表 host 资源数据。 |
| `client/src/win/decode_test.rs` | 输入 access-unit/keyframe 数、编码尺寸、Media Foundation / D3D11VA 解码调用均值/p95、GPU 完成均值/p95、像素比较及显式丢弃测试 | 这是针对已有 HEVC 文件的离线 decoder test；不是 session、不是首帧时间，也不是网络/显示 FPS。`--dump` 的输入文件不能进入仓库或报告。 |
| Mac `Control.swift`、`UdpServer.swift` 与 Rust viewer telemetry | Mac host JSONL 500 ms capture/encode/queue/send 样本；client RTT、capture-to-receive、reassembly、queue、decode、present、e2e 区间均值/p95、收帧/渲染帧、网络/解码丢帧、NACK、packet loss 计数 | 每条事件对应区间，不自动形成整场分位数。报告必须记录区间汇总方式和样本数；跨端时间值只有在时钟同步有效时才可按定义解释。当前该遥测没有通用 CPU/GPU/内存/电量/功耗/热状态字段。 |

## 移动视频与 Mac 原生 viewer 的补充观测

Android Agent 的 MediaCodec 输出时间不能当作采集时间。2026-12-12 的修复使用 BufferInfo.presentationTimeUs，并以有界的 System.nanoTime/native clock 夹读转换为 host 时钟；该来源是 VirtualDisplay Surface 提交，未包含提交前合成、用户操作或物理扫描。详细校准边界和真实 LAN 结果见 [Android 视频设备观测](../mobile-controlled-host-assessment/android-video-observation-2026-12-12.md)。旧实现输出时刻到收齐约 0.73 ms 的记录不再作为采集延迟证据。

Mac 原生 viewer 的显式 benchmark 输出中，received_frames_total 是接收累计值；layer_submitted_frames_interval 来自 VideoRenderer.takeShown，仅计上次采样以来交给 AVSampleBufferDisplayLayer 的样本。decoder_failures_total 是该 renderer 当前的失败计数，window_visible 和 layer_ready_for_display 是本次观察的状态。显示层 ready 不提供逐帧物理呈现确认，首次 ready 还受一秒轮询分辨率限制；不能把这些字段写成 displayed_frames、精确首帧显示时间或 capture_to_display 延迟。当前输出为这些物理显示指标明确保留 unmeasured。

Android 资源记录中的 CPU 按进程 utime+stime 差、CLK_TCK、采样时长和核数计算，PSS 是进程 TOTAL PSS。电量百分比、供电状态和电池温度分别记录；充电时电量不变不能推导功耗。不同窗口 FPS/延迟均值再取平均只保留窗口汇总语义，不形成逐帧 session 分布。iOS ReplayKit 原型没有可证明的 capture clock 映射，capture_us=0 代表未知且被接收统计排除；不能用样本进入或编码输出时刻填充完整 e2e。

## 统一字段语义

- `stream.requested` 是控制端请求值；`stream.negotiated` 是会话实际协商值。请求/目标 fps 不能替代 `received_fps` 或 `displayed_fps`。
- `time_to_first_frame_received_ms`、`time_to_first_frame_decoded_ms` 和 `time_to_first_frame_displayed_ms` 是三个不同阶段。来源只记录完整帧接收时，只填 received；其他阶段保持 `unmeasured`。
- `captured_frames`、`encoded_frames`、`received_frames`、`displayed_frames` 分阶段记录；编码 superseded、网络丢弃、解码 backlog 丢弃和显示/present 丢弃分开记录。不得把缺失的计数推算成丢帧数。
- `e2e_p50_ms` / `e2e_p95_ms` 仅用于单次 session 的逐帧端到端延迟分布。对窗口均值和窗口 p95 的二次聚合写到 `interval_e2e_summary_ms`，并注明 `aggregation` 和窗口长度；不能冒充 session p50/p95。
- 数值测量对象必须有数值 `value`、精确 `unit`、可追溯 `source`，有聚合时另写 `aggregation` / `sample_count`。不可观测值必须写 `{ "status": "unmeasured", "reason": "..." }`，对象中不得带 `value` 或单位。
- CPU/GPU/内存/功耗/热状态采用各平台实测工具；报告须在 `source` 说明工具和采样间隔。无共同采样器时保留 `unmeasured`，不合并或估算 host 与 viewer 值。
- 报告仅存测试结论和测量数字。禁止带入密码、邀请代码、原始地址、完整主机名、MAC、序列号、截图、帧数据、dump 文件和包含这些数据的原始日志。

## 可选 self-test 导出

普通 ScreenBridge 连接不会调用导出器，也不会新增运行时采样。macOS 上显式执行 `python3 tools/media_benchmark.py --selftest --output report.json` 会运行已有 `tools/selftest-mac.sh`，从本次 stdout 和本次启动时间之后的 telemetry JSONL 生成报告；已安装的 app 可用 `--app /Applications/ScreenBridge.app` 指定，脚本只调用现有 app，不构建或重新签名。缺少屏幕录制授权等 exit 2 仍会将 `skipped` 报告写入指定文件，再保留原 exit code。已有 stdout 与 telemetry 可用 `--stdout captured.txt --telemetry telemetry.jsonl --output report.json` 离线转换；如果 stdout 显示跳过或缺少可关联的首帧/流量证据，离线转换会舍弃 telemetry，防止误用旧会话记录。无 `--output` 时 JSON 写到标准输出；raw stdout、peer 地址和主机名不进入报告。

## 显式离屏 codec 对照

[`tools/codec_offline_probe.py`](../../../tools/codec_offline_probe.py) 仅在用户显式调用时生成 720p30、60 帧/2 秒的 `testsrc2` YUV420P，按 H.264/HEVC/AV1 顺序运行最多三轮；它不录屏、不调用 ScreenBridge，也不安装或打包 FFmpeg。结果使用独立 `screenbridge.codec-offline-probe` JSON，不能通过 session 报告 schema 冒充真实会话。最新记录见 [M2 离屏证据](evidence/m2-codec-offline-2026-12-13.md)。

同一编码通过 tee 写入临时视频文件和逐包 flush 的 framecrc；首包从 Popen 前计时至读到第一条包校验行，包含启动、初始化、读盘、tee/管道观测。编码吞吐是总帧数/墙钟；解码测量另外包含平台硬件帧下载（适用时）、YUV 写盘和 debug 日志处理。macOS wait4 统计仅归属 FFmpeg 子进程 CPU（单核 100%）及峰值 RSS（bytes 转 MiB），不能代表系统 media 服务、GPU、PSS 或功耗。PSNR/SSIM 只对同一输入的 60 帧作全分量聚合，不声称等质量码率收益。SVT 实际 preset/低延迟/CBR 配置和会影响解释的告警经白名单提取；原始日志、临时视频、设备私有标识及路径不进入产物。
