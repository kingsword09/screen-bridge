# Proposal

## Why

ScreenBridge 需要尽快形成一个可运行的跨平台基础，覆盖 Windows 与 macOS 双向桌面控制，并为手机控制桌面预留现成入口。项目目前只有空仓库；选用 MIT 许可的 uulan 作为功能骨架，可以先获得真实的屏幕采集、键鼠输入、低延迟编解码和移动控制端，再按独立 change 逐步补齐安全连接和公网能力。

## What Changes

- 将 uulan 的 MIT 许可代码纳入 ScreenBridge 仓库，并明确保留上游版权与来源说明。
- 将用户可见的产品名和安装包显示名统一为 ScreenBridge；保留暂不影响协议兼容的内部上游符号。
- 建立 Windows、macOS、iOS 与 Android 的项目基线；现有能力包括 Windows↔macOS 双向远控、Windows↔Windows/macOS↔macOS 协议路径，以及 iOS/Android 控制端。
- 本 change 只建立可审查的基础和项目身份，不宣称已实现应用层加密、公网直连/中继或移动设备被控。
- 记录现有传输为局域网直连且不加密的安全限制；仅在可信网络中试用，不将 TCP/UDP 端口暴露到公网。
- 将身份与会话加密、网络模式与自有信令/中继、移动端被控、兼容协议和 codec 扩展拆为后续独立 change。

## Capabilities

### New Capabilities

- `cross-platform-control`: ScreenBridge 桌面程序在 Windows 与 macOS 上既可控制也可接受控制，使用同一兼容协议，并由 iOS/Android 应用作为控制端连接桌面。

### Modified Capabilities

无。当前项目此前没有已归档的 OpenSpec 能力。

## Impact

- 代码：Rust workspace（`client`、`crates/core`、`crates/ui`、`crates/mobile-ffi`）、Swift macOS host、Android/iOS 控制端、Windows 服务与安装器。
- 文档：新增项目说明和上游来源/许可说明；更新现有功能描述，使当前网络限制清晰可见。
- 构建：依赖 Rust、Xcode/Swift、Android SDK/NDK 和现有平台原生工具；当前开发机尚未安装 Rust 工具链，需补齐后运行核心测试。
- 安全边界：本 change 不把明文协议包装成“安全远控”；公网连接必须等后续端到端加密与信令/中继 change 完成后才开放。
