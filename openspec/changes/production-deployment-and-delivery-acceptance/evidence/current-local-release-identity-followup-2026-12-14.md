# 当前本机发布身份复核

观察时间：2026-12-14T14:04:06Z。本轮只检查现存源码配置和磁盘上的发布候选，没有构建、签名、安装、启动或操作设备。

`tools/release_identity.py` 对 Android、macOS、Windows 与 iOS 的当前源码身份配置 **36 项全部通过**。范围是 `source_configuration_only`；签名指纹、实际升级行为、iOS 已 provision 的 entitlement 和 Windows/Apple 发布产物均不由这项源码审计判定。

现存 macOS 0.5.0 arm64 App/PKG 通过元数据与 payload 对照：App executable SHA-256 `9b3f02a27013796e8427d95c442305baad22a8f1d5d60830e44567be10ed3411`，PKG SHA-256 `58020c116563945d871f230252bd92902ab35530892e5c5c5c5371669434ec14`；App 为 ad-hoc 签名、PKG unsigned。该文件身份不能授予 `/Applications/ScreenBridge.app` 的 TCC 权限，也不证明 Developer ID 发布血缘或升级行为。

当前 Android Controller/Agent Debug APK 的 metadata 与源码匹配，签名结构有效，但 signer scope 仅是 Debug artifact；SHA-256 分别为 `423e821531644dfc029bcf0ace7afd34c2537dc9469eb53fa1a765fbfc669fb4` 和 `4e20f2a21da694d692200227260c96639617805b351b8051c5789c42a189aec9`。两份 Release APK SHA-256 为 `f8362c42529387320c75d7a4d3ef49dfdb8311c31dd594c1be8c42460de22418` 和 `6c055a8764475e89cff1229ce83e1c0ddc40c47e3299710c3cc2b05f7cd0f05b`；只读检查均以 `apk_signature_missing` 拒绝，不能发布或升级。

当前 iOS unsigned IPA SHA-256 `502ab689cf57114f3b916638088426b2d44eff22cf760d85789feded60d9a14e`，App 与 Broadcast Extension 的版本/身份元数据匹配源码，但没有嵌入签名或 provisioning profile；本机没有本次核验的 Windows `dist/screenbridge.exe` 或 installer。没有做设备安装、ReplayKit、Windows 原生安装或上一个受支持版本升级。

针对性 fixture 测试通过：release identity **15** 项、mobile artifact inspector **17** 项、desktop artifact inspector **10** 项。详细机器可读结果、artifact 哈希与未验证门槛见[JSON 记录](current-local-release-identity-followup-2026-12-14.json)。这些本机结果收紧了产物现状，但 production 4.2/4.3/5.1 与最终 release readiness 仍 pending。
