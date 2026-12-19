# Design

## Context

See proposal.md - Why. 当前产品在共享配置中提供 Native/4K 等分辨率和 30–144 fps 选项；Rust Windows host 使用 Media Foundation/NVENC 路径，Mac host 使用 ScreenCaptureKit/VideoToolbox，viewer 端各自使用平台解码器。`tools/selftest-mac.sh` 可运行本机 host/viewer loopback，并已有首帧、解码、端到端 p50/p95 和编码 telemetry 检查，但 loopback 不能证明跨设备、显示刷新率、热稳定或功耗。现有 Mac host 已在 HEVC encoder 创建失败或启动后 5 秒无 access unit 时重试 H.264，并有 self-test 覆盖；本 change 将其视为已有行为，不重做实现。

代码目前未接入 AV1 或 ProRes 的实时 host 编码、v3 codec capability negotiation 或 viewer 解码路径。H.264/HEVC 是现有 wire capability；新增 codec 不得靠测试参数或 UI 文案伪称已支持。

## Goals / Non-Goals

**Goals:**

- 将 4K、最高可行刷新率和 codec 作为可独立复现的真实设备场景，保存设备与软件版本、stream mode、网络和测量结果。
- 让可用的 self-test/telemetry 能以统一报告记录首帧、编码耗时、实际 FPS、丢帧、端到端 p50/p95、带宽和持续测试时长；依硬件可观测性记录 CPU/GPU/内存、功耗与热状态。
- 基于目标系统 SDK、实际硬件和可分发依赖，形成 AV1 go/no-go 结论及 ProRes 在低延迟屏幕流中的采用/不采用记录。
- 明确 loopback、目标机实测和 CI build 各自能证明的范围。

**Non-Goals:**

- 不重写或扩展现有 H.264/HEVC 协商及 HEVC→H.264 fallback。
- 不在本 change 接入 AV1/ProRes bitstream、修改 v3 wire protocol、购买/部署专用硬件或宣称所有设置档位都能达到标称 fps。
- 不将 Android 被控、ReplayKit、RDP 或 Apple Screen Sharing 纳入本次桌面编码基准；这些分别由其自身 change/真实 endpoint gate 验收。
- 不设跨机型通用的 CPU、功耗或延迟硬阈值；基准先建立测量分布和设备能力，产品阈值若需调整再独立决策。

## Decisions

### 4K 与高帧率分成独立场景

最低比较场景为 4K@60，以及设备支持的高刷新 profile（例如 1440p@120/144 或 1080p@144）。另记录设备确实支持的 4K@90/120 组合，但不要求所有 host 和 panel 都具备该 mode。分开测试避免把显示器刷新率、编码吞吐和压缩质量混成一个结论。

每次运行固定 codec、分辨率、请求 FPS、画质/码率、显示器模式、host/viewer 型号与系统版本、GPU/驱动、网络接口/类型、连接路径和 ScreenBridge commit。测试端记录实际协商的尺寸/FPS/codec；设备不支持的组合标为 unsupported 或 skipped，并记录证据，不算通过。

### 使用现有 telemetry 并以平台本机工具补充资源指标

先复用 Mac `--selftest`、v3 telemetry、Windows host/decoder telemetry 和现有指标，不再实现一套 session protocol。若报告确实缺失字段，只增加可选、脱敏、面向 benchmark 的 machine-readable 导出；不写入密码、桌面内容或私人地址。CPU/GPU/内存和能耗采用各平台公开的系统测量工具，并在报告标明采样方法、供电/电池状态及热状态；工具不支持的指标保留“未测”，不估算伪数据。

短期 loopback 适合作为编码/解码和 instrumentation sanity check；4K/高帧率跨端及持续稳定结论必须由实际 host/viewer 设备运行。建议持续轮次先固定为每场 30 分钟以观察热降频和排队，不将该时长宣传为长期可靠性认证。

### Codec 评估先于实现

AV1 调查覆盖 Windows/Mac encode/decode APIs、硬件代际和最低 OS、移动 viewer decode 现实、低延迟属性、profile/bit-depth/color compatibility、协商设计改动、依赖及发行许可证/专利风险和实测质量/资源收益。若可用设备或合法依赖不足以形成完整 host-to-viewer 路径，结论应为 no-go 或暂缓，不增加新协商值。

ProRes 调查比较其编码/解码延迟、目标画质下码率、硬件路径、接收端覆盖和专用后期制作场景价值。仅凭 Apple API 可调用不构成采用理由；若它无法满足低延迟和普遍互通目标，记录为不适合作为通用实时远控 codec。

两项结论均写入独立决策记录；go 意味着后续另开实现 change，不在本任务顺带接入 codec 或改变默认选项。

## Risks / Trade-offs

- [高端显示器、GPU、iOS/Android viewer 或 Windows RDP 主机缺席] → 先建出可用设备清单；将缺失组合与真实证据分开记录，保留阻塞状态。
- [操作系统遥测工具定义不同] → 报告工具、单位、采样间隔和环境，不横向比较无法对应的指标。
- [动态 bitrate、刷新率与 Wi-Fi 变化污染结果] → 有线低变量链路作为基线，另将 Wi-Fi/公网作为独立场景；每次运行记录实际网络与 telemetry。
- [AV1/ProRes 的宣传价值诱导提前集成] → 只有完整、安全且有硬件覆盖的 host-to-viewer go 决策才可开启下一步实现规划。
- [自测 loopback 结果被误认为跨平台产品性能] → 报告显著标注 loopback / emulator / real endpoint 类型，只有 real-device 结果计入设备验收。

## Migration Plan

本 change 只增加验证工具、结果与决策文档，不迁移用户配置，不改变线上 wire protocol。若 instrumentation 只用于自测，以可选参数启用且失败不阻塞正常 viewer。AV1/ProRes 如获批准，另立 change 设计协商、回退、license/packaging 和跨平台实机验收；若结论为 no-go，则同步 README 路线图与支持矩阵。
