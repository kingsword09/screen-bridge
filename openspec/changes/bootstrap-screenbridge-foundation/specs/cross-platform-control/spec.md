# Spec Delta

## Purpose

为 Windows 与 macOS 提供双向桌面远程控制，并在现阶段明确局域网传输和授权边界，作为后续安全公网连接的兼容基础。

## ADDED Requirements

### Requirement: Windows 与 macOS 双向控制
ScreenBridge SHALL 允许 Windows 和 macOS 桌面应用各自作为控制端或被控端，并支持 Windows↔Windows、Windows↔macOS、macOS↔Windows、macOS↔macOS 四种组合。

#### Scenario: 控制端与被控端使用不同桌面系统
- **WHEN** 一台安装 ScreenBridge 的桌面设备连接另一台安装 ScreenBridge 的桌面设备
- **THEN** 两端 SHALL 协商兼容的桌面会话，并允许控制端查看被控端画面和发送键鼠输入

#### Scenario: 主机未授权被控
- **WHEN** 被控端关闭“允许被控”或会话密码验证失败
- **THEN** 被控端 SHALL 拒绝新的控制会话，且不得注入任何远程键鼠输入

### Requirement: 局域网连接的安全状态须明确告知
在应用层加密实现前，ScreenBridge SHALL 明确说明当前屏幕、输入、剪贴板和文件传输未加密，只适合可信局域网，并 SHALL 不把该连接标记为安全或端到端加密。

#### Scenario: 用户开启被控
- **WHEN** 用户首次开启被控功能或查看被控连接状态
- **THEN** 应用 SHALL 显示“当前连接未加密，仅在可信局域网使用；不要将端口暴露到公网”的明确提示

#### Scenario: 用户查看连接路径
- **WHEN** 当前版本尚未提供公网连接能力
- **THEN** 应用 SHALL 将连接描述为局域网直连，且不得宣称已支持公网打洞或中继

### Requirement: 双端协商实时视频编码
桌面会话 SHALL 支持 H.264，并可在双方编解码能力都允许时使用 HEVC；无法确认双方兼容时 SHALL 回退至 H.264。

#### Scenario: 双方都有 HEVC 能力
- **WHEN** 控制端请求 HEVC 且被控端编码器和控制端解码器均支持协商的 HEVC 配置
- **THEN** 会话 SHALL 使用该 HEVC 配置传输实时画面

#### Scenario: HEVC 不兼容
- **WHEN** 任一端不支持协商的 HEVC 配置
- **THEN** 会话 SHALL 使用 H.264 建立画面流，而不是因 codec 不匹配而失败
