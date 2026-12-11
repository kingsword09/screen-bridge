# Spec Delta

## Purpose

定义 Android 与 iOS/iPadOS 作为 ScreenBridge 被控端时可声明、可授权和可验证的能力边界。该能力让用户知道移动设备是否能共享屏幕、接受输入、在后台维持会话，以及哪些平台限制会阻止双向互控。

## ADDED Requirements

### Requirement: Android controller 与被控端权限必须隔离
Android controller edition SHALL 不包含 MediaProjection 被控服务或其专用前台服务权限；被控实验能力 SHALL 仅出现在独立 agent edition，并在用户明确授予系统录屏权限后启动。

#### Scenario: 用户安装 Android controller edition
- **WHEN** controller APK 被安装并检查合并后的 manifest
- **THEN** APK SHALL 保留现有 application ID，且 SHALL 不声明 MediaProjection 前台服务权限或被控服务

#### Scenario: 用户安装 Android agent edition
- **WHEN** agent APK 被安装并启用“允许被控”实验
- **THEN** APK SHALL 使用独立 application ID，并 SHALL 仅在用户通过系统授权后运行 MediaProjection 前台服务

### Requirement: 移动被控能力必须按平台和系统状态声明
ScreenBridge SHALL 为 Android 与 iOS/iPadOS 分别声明屏幕共享、远程输入、音频、后台会话和分发限制；未通过平台权限或系统能力检查的项目 SHALL 显示为不可用或需要授权。

#### Scenario: Android 尚未授予屏幕采集权限
- **WHEN** Android 用户查看“允许被控”能力
- **THEN** ScreenBridge SHALL 显示需要 MediaProjection 授权，且不得显示“已可被控”

#### Scenario: iOS 只能使用系统屏幕广播能力
- **WHEN** iOS 用户查看“允许被控”能力
- **THEN** ScreenBridge SHALL 说明需要 ReplayKit Broadcast Extension 和系统录屏确认，并明确应用不能自行获得系统级键盘鼠标注入权限

### Requirement: 移动被控会话必须受前台和系统生命周期约束
ScreenBridge SHALL 在移动平台进入后台、锁屏、系统撤销录屏授权或终止前台服务时报告会话状态，并 SHALL 不声称会话仍能持续运行。

#### Scenario: Android 前台服务被停止
- **WHEN** Android 系统停止被控端前台服务
- **THEN** ScreenBridge SHALL 结束或标记远控会话已断开，并显示可理解的原因

#### Scenario: iOS Broadcast Extension 结束广播
- **WHEN** iOS ReplayKit 广播扩展结束或用户在系统界面停止录屏
- **THEN** ScreenBridge SHALL 结束屏幕流并显示广播已停止，控制端 SHALL 不继续显示已连接的活动画面

### Requirement: 移动平台不得伪造桌面级输入能力
ScreenBridge SHALL 分开声明移动端远程触控与远程键盘能力；系统未授权或当前构建未实现时 SHALL 标为不可用，不得据屏幕采集授权推断输入能力。

#### Scenario: iOS 没有系统输入注入权限
- **WHEN** iOS 被控能力检查完成
- **THEN** ScreenBridge SHALL 将屏幕广播与远程输入分开显示，并明确远程触控和键盘均不可用

#### Scenario: Android 没有 Accessibility 手势服务
- **WHEN** Android 没有当前构建集成且由用户显式启用的 AccessibilityService
- **THEN** ScreenBridge SHALL 将远程触控标记为不可用，并 SHALL 将普通非 root 通用硬件键盘注入单独标为 unsupported

### Requirement: 移动被控能力必须提供分发和隐私限制说明
ScreenBridge SHALL 在启用移动被控原型前说明系统录屏指示、用户可见的前台/广播通知、后台限制、应用商店政策和会话中可能暴露的屏幕内容；说明 SHALL 与实际平台行为一致。

#### Scenario: 用户准备开启移动被控
- **WHEN** 用户在移动端打开“允许被控”设置
- **THEN** ScreenBridge SHALL 在授权前展示平台限制和停止会话方式，且不得暗示可以绕过系统隐私提示或商店规则
