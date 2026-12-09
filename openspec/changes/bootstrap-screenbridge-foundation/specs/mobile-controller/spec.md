# Spec Delta

## Purpose

让 iPhone、iPad 和 Android 设备作为远程控制端连接 ScreenBridge 桌面主机，同时把移动端被控能力明确留作以后单独实现的能力。

## ADDED Requirements

### Requirement: 移动设备控制桌面主机
ScreenBridge 的 iOS/iPadOS 与 Android 应用 SHALL 能连接 Windows 或 macOS ScreenBridge 被控端，并提供适合触屏和软键盘的远程查看与输入方式。

#### Scenario: 移动端连接已授权桌面
- **WHEN** 移动端用户选择已发现或手动填写的 Windows/macOS 主机，并通过主机授权
- **THEN** 移动端 SHALL 显示远程桌面，并能通过触控、虚拟鼠标或键盘发送远程输入

#### Scenario: 移动端连接失败
- **WHEN** 主机不可达、密码错误或系统权限不足
- **THEN** 移动端 SHALL 保留本地界面可操作性，并显示可区分的连接失败原因

### Requirement: 移动端被控能力不得被误报
在移动设备被控端尚未实现前，ScreenBridge SHALL 将 iOS、iPadOS 和 Android 定位为控制端，不得将其显示为可接受桌面远控的主机。

#### Scenario: 用户查看附近设备
- **WHEN** 桌面设备浏览 ScreenBridge 发现结果
- **THEN** 尚未实现被控的移动设备 SHALL 不出现在可控制主机列表中
