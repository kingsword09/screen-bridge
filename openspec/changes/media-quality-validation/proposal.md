# Proposal

## Why

ScreenBridge 已提供最高 4K 分辨率和 144 fps 配置，并在现有平台通路中使用 H.264/HEVC，但项目尚无覆盖真实设备、持续运行和端到端显示的统一质量基线。AV1 与 ProRes 目前未接入；在硬件覆盖、延迟、功耗、打包依赖和许可边界经过评估前，不应把它们当作计划可支持的实时 codec。

## What Changes

- 定义可复现的设备、显示器、网络路径、分辨率、帧率和 codec 测试矩阵，以及结果记录格式。
- 补齐并执行 4K 与高帧率桌面 host/viewer 的真实设备媒体测试，记录首帧、编码与端到端延迟、实际帧率、丢帧、资源使用、带宽和持续运行稳定性；只将设备实际支持的组合记为通过。
- 审视现有 H.264/HEVC 遥测和自测覆盖，并在测量缺项时补齐必要的 benchmark 输出。已实现的 HEVC 编码失败或不产帧时回退 H.264 逻辑不在本 change 重复实现。
- 调研 AV1 在目标系统中的硬件编解码覆盖、低延迟能力、协商与兼容成本、依赖许可和分发约束，产出有证据的 go/no-go 决策。
- 评估 ProRes 对桌面远控的延迟、码率、资源和兼容性价值，记录采用或不采用的理由；本 change 不实现 ProRes 或 AV1 编码。
- 更新 README 的媒体质量状态与后续 codec 路线图；真实设备缺失时明确标记受阻，不用 loopback 或构建通过代替设备结论。

## Capabilities

### New Capabilities

无。本 change 只增加媒体测试与评估证据，不改变会话运行时行为。

### Modified Capabilities

无。现有 `bootstrap-screenbridge-foundation` delta 已定义 H.264/HEVC 协商合同，本 change 不修改该合同。

## Impact

- 现有 Mac self-test/遥测、Windows Media Foundation/NVENC 编码和各 viewer 解码观测；必要时新增可选本地 benchmark 报告工具。
- 新增设备矩阵、测量方法、codec 决策记录及 README 状态更新。
- 不修改 v3 wire protocol、默认 codec 协商、HEVC fallback、移动被控能力或发行依赖。
