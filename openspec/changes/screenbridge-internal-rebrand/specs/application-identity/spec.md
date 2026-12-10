# Spec Delta

## Purpose

让 ScreenBridge 统一内部应用标识，同时保证既有安装可升级、用户数据可迁移，且内部改名不改变远程会话协议兼容性。

## ADDED Requirements

### Requirement: 平台升级身份保持稳定
ScreenBridge SHALL 保持已发布平台应用的升级标识和签名要求，使内部 module、namespace 或可执行文件改名不会把更新变成另一个应用。

#### Scenario: 更新 iOS 或 Android 应用
- **WHEN** 用户安装新的 ScreenBridge 版本覆盖已安装版本
- **THEN** iOS bundle identifier、Android applicationId 和 Android 发布签名 SHALL 保持既有值，使系统按应用更新处理

#### Scenario: 更新 macOS 应用
- **WHEN** 用户用新版本替换现有 ScreenBridge.app
- **THEN** 应用 bundle identifier 和受信任的发布签名要求 SHALL 保持稳定，原应用数据仍可被新版本读取

### Requirement: 旧版用户数据安全迁移
ScreenBridge SHALL 在新数据位置不存在时迁移或读取旧版 uulan 用户数据；迁移 SHALL 保留原数据，并且 SHALL 不用旧数据覆盖已存在的新数据。

#### Scenario: 首次启动时只有旧版数据
- **WHEN** ScreenBridge 的新数据目录不存在而旧版 uulan 数据目录存在
- **THEN** ScreenBridge SHALL 将旧配置和偏好迁移到新位置或安全地从旧位置读取，且既有设备、密码和设置 SHALL 保持可用

#### Scenario: 新旧数据同时存在
- **WHEN** 新版和旧版数据位置都包含用户数据
- **THEN** ScreenBridge SHALL 保留并优先使用新版数据，且 SHALL 不覆盖或删除仍未迁移的旧版数据

### Requirement: 内部改名不改变会话协议
ScreenBridge SHALL 将内部 crate、module、FFI、JNI 和包名改动与远程会话线协议分离；内部改名 SHALL 不改变同版本客户端与主机的兼容性或安全协商结果。

#### Scenario: 更新后建立安全会话
- **WHEN** 支持当前安全会话协议的 ScreenBridge 控制端连接被控端
- **THEN** 双方 SHALL 继续按原协议完成认证和加密会话，且 SHALL 不因内部标识改名回退到旧明文协议

#### Scenario: 安装器发现旧版 Windows 服务
- **WHEN** ScreenBridge 安装器检测到旧版 uulan 服务或安装目录
- **THEN** 安装器 SHALL 停止并迁移或卸载旧服务后安装 ScreenBridge 服务，且 SHALL 保留可迁移的主机配置
