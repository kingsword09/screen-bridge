# 媒体路线图证据快照

记录日期：2026-12-12。状态依据当前工作树中的任务、测量报告和脱敏设备记录；工作树基于 commit 829ea1a7fd87，但包含未提交实现，不能把该 commit 视为下列新实现的发布版本。复跑或正式验收前须固定实际 commit/tag 和构建产物。

## Scope

本快照汇总已经取得的证据与仍缺失的验收项，不进行新的屏幕采集，不重签名或重新申请录屏权限。媒体质量 change 仍为 **5/11**；task 4.1 保持未完成。Android 被控原型由 mobile-controlled-host-assessment 验收，其结果在本文件仅作为观测方法与平台边界参考，不替代本 change 的桌面 4K/高刷基线。

| 场景 | 当前证据 | 能证明的范围 | 尚未证明的范围 |
|---|---|---|---|
| Mac M2 同机 HEVC 4K@60 loopback | [设备矩阵的历史记录](../device-matrix-v1.md)：视频/HEVC 有局部数字，整套 self-test 曾因文件安全连接失败而 exit 1；[最新机器报告](../samples/mac-selftest-4k60-v1.json)为 skipped | 历史运行中本机采集、编码与局部解码路径曾有输出；最新报告不会复用旧 telemetry | 两台桌面真机互通、稳定 60 fps、物理显示帧、完整 e2e、资源/功耗与持续热状态 |
| BKL-AL20 Android10 → Mac M2，800×1600 H.264 LAN Wi-Fi | [Android 视频设备观测](../../mobile-controlled-host-assessment/android-video-observation-2026-12-12.md)包含修复后的 headless 与 native viewer 短时运行 | 该设备组合真实收到视频，显示层接收画面；部分 CPU/PSS、电量/温度与 Surface 到收齐测量 | 桌面 4K/高刷、实际物理呈现帧、完整屏幕到屏幕延迟、持续负载与功耗 |
| iOS ReplayKit H.264 视频原型 | [广播实验](../../../../mobile/ios/BROADCAST-EXPERIMENT.md)：合成像素/VideoToolbox/fixture、FFI、Simulator 与 unsigned device archive 可构建 | 最小视频 adapter 与工程整合可验证 | 真机 ReplayKit、已 provision 的共享组/Keychain、广播生命周期、真实收流及媒体性能；不构成 AV1 证据 |
| AV1 host/viewer 组合 | [官方 API/硬件/许可研究矩阵](../av1-host-viewer-matrix-v1.md) | 具体硬件代际和 API/分发候选及必须逐设备探测的边界 | 本项目 AV1 bitstream 互通、同内容 H.264/HEVC 对照、质量/码率/延迟/功耗；没有运行时 AV1 |
| ProRes 交互式屏幕流 | [no-go 决策](../prores-interactive-decision-v1.md) | 公开目标码率、平台覆盖与授权成本不足以支持当前通用远控采纳 | 本项目 ProRes 实测性能；未添加 codec、运行时协商或依赖 |

## Android observation boundary

修复后的 headless 运行记录 H.264 800×1600、目标 30 fps / 4000 kbps；资源采样 44.06 秒，41 个约一秒窗口，设置页与四次滚动。窗口 FPS 均值 4.527、最大 26.1，平均码率 1.393 Mbit/s；内容更新不连续，不能据此声称持续运动内容已经达到目标 FPS，也不能从一次窗口峰值证明所有设备均符合帧率上限。

Surface 提交到收齐的非空窗口均值再取算术平均为 22.395 ms，包含编码与传输；它不是整场逐帧 p50/p95，更不是物理屏幕到屏幕延迟。100.22 ms 是既有 headless consumer 的时间戳到出队最大值，不与前述平均值构成同一阶段的平均/最大组合。旧实现约 0.73 ms 漏计编码阶段，只能解释为旧“编码输出到收齐”参考，已撤销作为采集延迟证据的用途。

该 headless 运行的 CPU 按八核归一化为 3.628%，TOTAL PSS 约 91.3→93.6 MiB；电量 100→100%、AC 供电、温度 30→30°C。CPU 是进程计数差而非平台间通用占用口径，电量百分比在供电状态下不能推导功耗。该短运行没有覆盖 30 分钟稳定性。

重建后的 native viewer 另有 25.92 秒资源样本、21 个约一秒观察：累计收到 135 帧、交给显示层 135 帧，记录到的 decoder failure 计数为 0；window_visible 与 layer_ready_for_display 为 true。第一次 ready 观察为 controller 创建后 1746.964 ms，受一秒轮询分辨率限制，不能作为精确首帧。显示层提交、ready 与窗口可见均不能证明每一帧已扫描至物理屏幕；displayed_frames、capture_to_display_ms 仍为 unmeasured。每次结束后 Agent 共享停止且 MediaProjection=null。

## Mac loopback and authorization identity

历史 loopback 记录的 host/viewer 为同一台 Mac14,3 / Apple M2，显示模式 3840×2160@60；HEVC 首帧接收 33 ms，四个 500 ms 区间的延迟均值中位数 12.9 ms、区间 p95 中位数 14.6 ms。这些历史局部统计不是会话逐帧分位数，文件安全连接失败也使整套结果不能标 pass。

SelfTest 的 session binding 已修复，但此后没有新的完整运行结果。最新 JSON 明确为 skipped、协商流与媒体指标为 unmeasured，没有复用旧 telemetry。用户已给予 Mac 录屏授权；当前测试 bundle 尚未对应已授权身份。后续应先解决原有应用路径/签名身份的对应，不通过重签名或反复要求用户授权获取新结果。

## Remaining acceptance

| 原任务 | 必需证据 | 当前缺项 |
|---|---|---|
| 2.1 真实 4K@60 | 两台目标桌面 host/viewer，H.264/HEVC 可用组合，实际协商、首帧、编解码、收帧/显示帧、丢帧、资源和热状态 | 尚无满足该范围的跨设备报告；本机 loopback 与 Android 800×1600 不计入 |
| 2.2 最高刷新档 | 至少评估 1440p@120/144 与 1080p@144，记录目标显示模式、设备/驱动、实际 FPS 与网络 | 尚无高刷显示器和对应桌面设备组合的真实验收记录 |
| 2.3 30 分钟持续运行 | 选定 4K/高刷 profile 的热、延迟/FPS 漂移、内存、失败恢复；有线、Wi-Fi、公网分别建档 | 当前短时记录不覆盖该时长与 profile，真实公网条件也未取得 |
| 2.4 观测回归与真实报告 | 新 benchmark 回归、Mac self-test、可用桌面构建及脱敏真实设备矩阵/报告 | 报告工具测试可通过；完整 Mac self-test 和目标桌面设备报告仍缺 |
| 3.2 AV1 同条件比较 | 兼容真机上固定内容、网络、分辨率/刷新档，比较 H.264/HEVC/AV1 的质量、流量、首帧/编解码、CPU/GPU 与功耗 | 官方能力研究不能替代实测；缺少已验证 AV1 编码及完整 host-to-viewer 设备链路 |
| 4.1 路线图收尾 | 根据上述已验证桌面设备结果更新 README/codec 决策，列明表现与未覆盖硬件 | 本快照和现有 README 只记录当前状态；真实 4K/高刷表现及 AV1 性能决策未具备，任务保持未完成 |

ProRes 当前 no-go 不意味着“无法低延迟编码”；它记录当前通用远控收益证据不足、带宽/互通/授权成本未被抵消。若需求和合法完整设备路径改变，须按决策文档的重开门槛重新比较。AV1 仍处于研究和待测阶段；两者均不得通过文案或本地常量宣称已经支持。

## Evidence handling

逐项语义按 [统一测量方法](../measurement-methods-v1.md) 和 [v1 JSON Schema](../measurement-report-v1.schema.json)；真实报告必须标测试类型、设备、软件构建、网络及供电条件。缺少的值保持 unmeasured，不用请求 FPS、layer enqueue、其他设备结果或窗口汇总补齐。报告不提交屏幕、视频、原始日志、地址、账号或凭据。
