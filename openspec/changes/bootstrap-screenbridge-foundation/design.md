# Design

## Context

本仓库原本为空。现有基线来自 uulan commit `90c7dda`：Rust 负责共享协议、Windows host/controller 和 GPUI 桌面界面；Swift 负责 macOS 桌面端和 Apple 媒体路径；Kotlin/SwiftUI 移动应用目前是控制端。协议 v2 通过局域网发现和 TCP/UDP 直连，但屏幕、控制、剪贴板与文件数据未加密。

## Goals / Non-Goals

**Goals:**

- 以可复用的原生实现快速获得 Windows/macOS 双向桌面控制和移动控制端基线。
- 对外使用 ScreenBridge 品牌，保留清晰的 MIT 上游来源及版权说明。
- 在被控开关附近明确显示未加密风险，避免用户将局域网原型误认为安全公网产品。

**Non-Goals:**

- 本 change 不新增加密层、设备密钥配对、信令服务、ICE/TURN 或公网连接。
- 本 change 不支持 Android/iOS 作为被控端。移动端被控要按平台权限能力单独设计。
- 本 change 不新增 AV1、ProRes 或 RDP/Apple Screen Sharing 兼容客户端。
- 不改变协议 v2 的线上格式，避免这次品牌和基线导入造成不必要的互操作断裂。

## Decisions

### 采用 uulan 的 MIT 代码作为桌面功能基线

把上游 `90c7dda` 的源文件纳入本仓库而非用子模块，之后在自己的仓库按 OpenSpec change 演进。保留 MIT LICENSE，并新增来源说明记录上游仓库、版本、commit 和未改动的第三方许可。相较从零重写采集、编码、键鼠和多平台 FFI，这能先提供真实可运行的四种桌面组合。

### 品牌先改可见表面，内部符号暂时保留

重命名窗口标题、关于页、系统安装包显示名、移动应用显示名和产品说明；当前 Rust crate、Swift module、协议字段和 FFI 符号仍保留上游命名，以降低一次性机械重命名造成的跨语言 ABI 风险。后续若重命名内部模块，单独开 change 并保持协议兼容。

### 明确局域网明文状态，不冒充安全连接

在被控页显示警告，写明当前所有远控数据未加密、只适合可信局域网，禁止将端口暴露到公网。该提示是本 change 的明确安全边界；真正的技术防护由后续会话加密 change 实现，提示文字不等于加密保护。

### 维持现有实时媒体协议和 codec 基线

保留 H.264/HEVC 能力协商和现有低延迟媒体通路。H.264 是共同回退；HEVC 只有在两端硬件和配置兼容时启用。AV1/ProRes 与媒体管线无关的 RDP 兼容不纳入本 change。

## Risks / Trade-offs

- [上游现有协议明文] → 在主机授权页持续展示风险，不宣称安全；在应用层加密完成前把产品明确限定为可信局域网原型。
- [上游版本的 Windows↔Windows、macOS↔macOS 实机覆盖有限] → 代码导入不等于组合验收；测试任务覆盖四种组合的协议/主机测试，硬件实测限制如实记录。
- [macOS/iOS/Android 构建依赖平台 SDK] → 核心 Rust 测试与平台打包分别验证；当前开发机缺少 Xcode 完整版和 Android SDK 时记录为环境限制，不伪称构建通过。
- [应用内保留 uulan 模块名] → 来源文档解释这是内部上游符号；所有用户可见名称仍统一为 ScreenBridge。

## Migration Plan

本 change 是空仓库的首个基线导入，没有既有用户数据或已发布版本迁移。安装包使用新的 ScreenBridge 产品标识；不尝试读取或覆盖用户机器上已安装的 uulan 配置目录。
