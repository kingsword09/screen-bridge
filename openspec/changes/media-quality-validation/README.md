# media-quality-validation

记录 4K/高帧率媒体质量验收，并对 AV1/ProRes 实时远控可行性作出可复核决策

[M2 短时离屏 codec 对照](evidence/m2-codec-offline-2026-12-13.md) 补充了同一 720p30 合成内容、目标 4 Mbit/s、三轮 FFmpeg VideoToolbox H.264/HEVC 与软件 SVT-AV1 的可复跑记录；[脱敏 JSON](evidence/m2-codec-offline-2026-12-13.json) 保留逐轮配置和计量定义。它不证明 ScreenBridge 会话、目标设备、跨端、4K/高刷或功耗；任务 3.2 保持未完成，运行时 AV1 维持暂不采纳。

[2026-12-13 媒体路线图快照](evidence/media-roadmap-2026-12-13.md) 补入与Android真机Agent哈希绑定的LAN接收/显示层提交结果、本轮Android/iOS/macOS本地构建与Rust回归，以及当前真实4K/高刷新验收缺项。移动样本仍不计入桌面4K/高刷任务；macOS self-test 当前因授权bundle身份不匹配而跳过，AV1设备级对照和持续热测试仍pending。

最新状态见 [2026-12-14 媒体设备与 self-test 复核](evidence/media-roadmap-2026-12-14.md)：本地 `dist/ScreenBridge.app` 存在但 Screen Recording preflight 拒绝，新的脱敏报告为 `skipped`，所有本次媒体字段仍 `unmeasured`。当前4K面板活动缩放为1920×1080@60Hz；没有产生新的媒体样本。

2026-12-14T17:57Z 新增 [M2 4K@60 H.264/HEVC/AV1 离屏对照](evidence/m2-codec-offline-4k60-2026-12-15.md)及脱敏 [JSON](evidence/m2-codec-offline-4k60-2026-12-15.json)：同一120帧合成YUV420P源，H.264/HEVC为强制 VideoToolbox 硬编/解，AV1 为 SVT/libdav1d 软件路径。AV1 请求 preset 13 实际被映射至11，低延迟模式下 maxrate 被忽略；该短片显示其实际码率高于硬件 H.264/HEVC 且质量指标较低，但这是一轮合成内容对照，非等质量曲线或 ScreenBridge 实时测试。离屏 FPS、首包时间、CPU/RSS 均含进程或 I/O 开销；逐帧/e2e 延迟、物理显示、目标设备兼容、GPU、功耗与热状态仍未测。AV1 维持 no-go pending target-device evidence，任务3.2不勾选。
