# Proposal

## Why

手机控制 Mac 时，现有双指捏合只能放大本机画面，三指只能点中键。用户需要在远端应用内缩放、旋转并切换窗口和桌面。

## What Changes

- 在支持该能力的 Mac 会话提供可选多指手势，保留原有模式。
- iOS 和 Android 共用手势识别，通过已有加密通道向 Mac 发送有界动作。
- 记录开源实现、公开接口和真机验证边界，说明与硬件触控板的差异。

## Capabilities

### New Capabilities

- `remote-mac-trackpad` 负责移动端多指输入和 Mac 端分发。

### Modified Capabilities

无。

## Impact

涉及 Rust 会话和移动桥接、两端触控视图与偏好、Swift Mac 主机和协议文档。沿用现有认证和辅助功能授权，无新增第三方依赖。
