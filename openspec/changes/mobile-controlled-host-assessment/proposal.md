# Proposal

## Why

ScreenBridge 当前把 Android/iOS 作为控制端，尚未定义手机或平板作为被控端时的屏幕采集、输入注入、后台运行和系统权限边界。整体产品目标包含跨端双向互控，因此需要先用真实平台 API 和分发限制做一次可执行评估，避免把桌面端能力直接假设可以移植到移动系统。

## What Changes

- 记录 Android 作为被控端的屏幕采集、触控/键盘注入、前台服务、锁屏/后台和 Play 分发约束。
- 记录 iOS/iPadOS 作为被控端的 ReplayKit Broadcast Extension、屏幕录制提示、输入注入限制、后台和 App Store 约束。
- 定义“可实现的移动被控能力”与“平台明确不支持的能力”，在 UI 和产品文档中避免展示不可用的双向控制选项。
- 为后续可行的 Android 被控原型和 iOS 屏幕广播原型提供权限、生命周期、协议适配和验收边界；本 change 不把评估结果伪装成已完成的移动被控实现。
- 将 `KUkuvm/kuku-remote` 的公开实现纳入只读技术参考，比较 Android MediaProjection/Accessibility 与 iOS ReplayKit 的边界；不复制其 AGPL-3.0-only 代码。

## Capabilities

### New Capabilities

- `mobile-controlled-host`: 定义移动设备作为被控端时的能力声明、权限状态、会话生命周期和平台限制。

### Modified Capabilities

无。

## Impact

- Android Manifest、前台服务、MediaProjection/输入注入实验代码和系统版本矩阵。
- iOS 主 App、ReplayKit Broadcast Extension 评估、权限/录屏提示和 App Store 分发说明。
- Rust v3 host/session 接口的移动适配边界，以及连接 UI 的能力声明模型。
- 文档、OpenSpec 验收记录和后续原型任务；不改变现有桌面被控端或移动控制端的会话协议。
