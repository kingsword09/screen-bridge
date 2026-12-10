# Spec Delta

## Purpose

让 ScreenBridge 用户在连接前和会话期间明确知道当前使用的连接路径、设备可达情况与会话阶段，并避免把局域网发现误认为会话已经连通。

## ADDED Requirements

### Requirement: 当前连接路径清楚且不夸大能力
ScreenBridge SHALL 在设备列表和活动会话状态中显示当前连接路径；当前实现只提供 IP 直接连接，且 SHALL 不将其描述为公网打洞或中继连接。

#### Scenario: 选择局域网发现到的设备
- **WHEN** 用户选择通过局域网发现的在线设备
- **THEN** ScreenBridge SHALL 显示 IP 直连，并在可得时显示本机到对端的有线或 Wi-Fi 路径信息

#### Scenario: 手动输入 IP 地址
- **WHEN** 用户手动输入 IP 或 IP:端口
- **THEN** ScreenBridge SHALL 显示正在使用 IP 直连，且 SHALL 不声称已建立公网或中继路径

#### Scenario: 当前没有可用的公网路径
- **WHEN** 用户查看可选连接路径
- **THEN** ScreenBridge SHALL 只提供已实现的 IP 直连方式，并 SHALL 明确说明公网打洞和中继尚不可用

### Requirement: 发现状态区分搜索中和搜索完成
设备页 SHALL 区分正在搜索、搜索完成且找到设备、搜索完成但没有设备三种状态。

#### Scenario: 搜索尚未结束
- **WHEN** 局域网扫描或已保存地址的单播探测仍在运行
- **THEN** ScreenBridge SHALL 显示正在搜索设备

#### Scenario: 搜索完成且找到设备
- **WHEN** 扫描和已保存设备探测完成并返回一个或多个设备
- **THEN** ScreenBridge SHALL 显示可选择设备及其在线状态和已知链路类型

#### Scenario: 搜索完成但没有设备
- **WHEN** 扫描和已保存设备探测完成且没有返回设备
- **THEN** ScreenBridge SHALL 显示未发现设备及可操作的下一步提示，且 SHALL 不再显示正在搜索

### Requirement: 最近设备可达状态与连接状态独立
ScreenBridge SHALL 分别表示设备的最近可达性和当前会话状态；设备被发现 SHALL 不被表示为会话已连接。

#### Scenario: 最近设备未响应
- **WHEN** 保存的设备本轮扫描和单播探测均无响应
- **THEN** ScreenBridge SHALL 将其显示为离线或未响应，并允许用户重试或移除记录

#### Scenario: 会话正在握手
- **WHEN** 用户发起连接且安全握手或会话协商尚未完成
- **THEN** ScreenBridge SHALL 显示正在连接，且 SHALL 不显示为已连接

#### Scenario: 会话已建立
- **WHEN** 安全握手与会话协商成功
- **THEN** ScreenBridge SHALL 显示已连接及可用的对端信息

#### Scenario: 会话断线并自动重连
- **WHEN** 已建立会话的网络中断且客户端正在尝试重连
- **THEN** ScreenBridge SHALL 显示正在重连，并在重连成功或失败时更新为对应状态

#### Scenario: 会话结束或连接失败
- **WHEN** 用户取消、主动断开、握手失败或连接最终失败
- **THEN** ScreenBridge SHALL 清除活动会话状态并显示具体结束或错误原因

### Requirement: 各客户端的连接状态含义一致
桌面、iOS 和 Android 客户端 SHALL 对连接路径、设备可达性和会话生命周期使用一致的用户可理解状态。

#### Scenario: 同一状态在不同客户端展示
- **WHEN** 用户在任一受支持客户端查看相同连接阶段
- **THEN** ScreenBridge SHALL 使用含义一致的状态标签，并 SHALL 保留平台所需的具体错误信息
