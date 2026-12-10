# Proposal

## Why

ScreenBridge 已采用自己的产品名称，但 Rust crate、Swift package、FFI、Android Kotlin namespace 和打包入口仍有多处继承的内部名称，开发和排查构建问题时容易混淆。现在统一内部标识，同时保留已发布应用的升级身份和用户数据，避免品牌整理破坏安装、权限或配置。

## What Changes

- 将 Rust crate/binary、Swift package/module、C FFI header/symbol、Android namespace/JNI 和平台打包产物统一为 ScreenBridge 标识。
- 保持 iOS bundle identifier、Android applicationId、macOS bundle identifier、会话线协议与现有 Android 签名证书不变，确保既有安装可原位升级。
- 将旧版 uulan 配置、偏好、Windows service、日志和临时文件作为迁移/清理来源保留；新版本默认写入 ScreenBridge 路径，不覆盖已存在的新数据。
- 继续接受发布流水线和本机证书配置使用的旧环境变量别名，减少改名期间的维护中断。

## Capabilities

### New Capabilities

- `application-identity`: 统一 ScreenBridge 内部应用标识，同时保留既有安装身份、配置和系统服务的迁移兼容性。

### Modified Capabilities

无。当前仓库没有归档到 `openspec/specs/` 的主规格。

## Impact

- Rust workspace 与 Windows/macOS 应用入口、服务和安装器。
- Swift package、Apple C FFI、iOS XcodeGen 工程和 xcframework 构建脚本。
- Android Gradle namespace、JNI 名称、Kotlin 包路径和测试。
- Windows/macOS 数据目录、服务配置、安装更新、权限与签名；Android/iOS 本机偏好迁移。
- CI 工作流、开发文档和 ScreenBridge 预览/打包入口。
