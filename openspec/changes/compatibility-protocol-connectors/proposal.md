# Proposal

## Why

ScreenBridge 的整体目标包含 Windows RDP 和 Apple 屏幕共享兼容连接，但现有会话入口、认证字段和渲染通路都假定对端使用 ScreenBridge v3。用户需要从自己的设备列表和连接界面选择这些现有系统服务，同时清楚看到各协议的凭据、网络路径和安全边界；不能把协议选择混进 ICE/TURN 网络路径，也不能把不支持的加密能力显示为可用。

## What Changes

- 增加独立的桌面兼容协议选择与连接目标模型，覆盖 ScreenBridge、Windows RDP 和 Apple Screen Sharing；首次交付以 Windows/macOS 桌面控制端为范围，移动端沿用 ScreenBridge 协议并保留后续扩展接口。
- 在 ScreenBridge 自有连接界面和会话生命周期中接入兼容 connector；调研并验证可复用的 RDP 与 RFB/Apple Remote Desktop 客户端引擎、凭据交互、输入和画面输出，不依赖外部 viewer 作为唯一入口。
- 明确 Windows RDP、Apple Screen Sharing/VNC 的服务端前提、平台支持、认证与会话加密差异；对无法满足产品安全边界的 Apple RFB 安全类型或网络场景 SHALL fail closed 并解释原因。
- 让兼容协议声明自己支持的网络路径。协议选择与网络路径设置 SHALL 保持独立；没有被控端协商代理时，不得把 RDP/RFB 静默改走 ScreenBridge ICE/TURN 中继或退回 ScreenBridge 协议。
- 本 change 不修改 ScreenBridge v3 wire protocol，不要求兼容目标安装 ScreenBridge host，也不把 RDP/Apple Screen Sharing 的平台特有限制隐藏在通用设置中。

## Capabilities

### New Capabilities

- `desktop-compatibility-protocols`: 桌面 viewer 选择和建立 ScreenBridge、Windows RDP、Apple Screen Sharing 会话，报告协议能力、认证/加密状态、服务端要求及网络路径限制。

### Modified Capabilities

无。当前主规格目录没有协议选择能力；网络策略与协议选择分离的现有合同位于 `self-hosted-internet-connectivity` delta spec，本 change 会遵守该合同。

## Impact

- Rust `SessionRequest`、桌面连接状态、配置序列化和 Windows GPUI / macOS Swift viewer 会话入口。
- 可能新增的 IronRDP、RFB/Apple ARD connector、平台 TLS/凭据存储与构建产物；在选定依赖前记录许可证、维护状态、认证类型和跨平台构建覆盖。
- ScreenBridge v3 网络路径策略、设置 UI、协议能力提示和打包授权说明；移动端兼容协议入口属于后续范围。
