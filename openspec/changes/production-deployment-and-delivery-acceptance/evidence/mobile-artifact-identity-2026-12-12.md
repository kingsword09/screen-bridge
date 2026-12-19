# 2026-12-12 本地移动产物身份检查

## Scope

基线为 829ea1a 加当前未提交工作树。本次直接读取已有 Android controller/agent Debug APK 与 iOS unsigned IPA，不安装设备、不重签名、不请求权限，也不解压到文件系统。结果只证明这三个确切文件的公开身份、版本与有限签名状态；不证明 release tag、已支持发行版本的签名血缘、原位升级、ReplayKit 或 App Group/Keychain 实际授权。因此 production task 4.2 继续未完成。

本地构建与首次检查属于 2026-12-12 的连续工作，最终边界复核跨入 2026-12-13（Asia/Shanghai）；文件名保留同一轮验收日期，不表示未来重建产物也通过。

新增工具 [inspect_mobile_artifacts.py](../../../../tools/inspect_mobile_artifacts.py) 从仓库声明读取各移动平台自己的版本，不把 desktop Cargo 版本与移动 App 版本混用。APK 由已安装 Build Tools 36.0.0 的 aapt2 读取 package/version/debuggable，apksigner 实际执行 verify --print-certs；签名校验失败或证书摘要解析失败均拒绝。报告不输出证书 DN、工具原始文本、账号、私钥或绝对路径。

IPA 通过标准库 ZIP/plist 读取 App 与 Broadcast Extension 身份及 ReplayKit 声明，并扫描包内两个 Mach-O executable 的 load commands。没有 LC_CODE_SIGNATURE 和 _CodeSignature 资源才报告 unsigned，不依赖文件名里的 unsigned 字样；发现签名只代表存在，不能证明合法性，按本仓库 unsigned 包策略拒绝通过。实际 provisioned App Group/共享 Keychain 仍为 not_checked。ZIP 拒绝路径穿越、绝对/Windows 路径、重复项、符号链接、加密成员、数量与解压后大小超限；读取元数据与 executable 有上限，检查前后核对文件 SHA-256。

## Commands

运行 python3 tools/inspect_mobile_artifacts.py，并分别指定：

- --apk controller=mobile/android/app/build/outputs/apk/controller/debug/app-controller-debug.apk
- --apk agent=mobile/android/app/build/outputs/apk/agent/debug/app-agent-debug.apk
- --ipa dist/screenbridge-ios-0.1.0-unsigned.ipa
- --pretty

测试命令：python3 -m unittest discover -s tools -p 'test_inspect_mobile_artifacts.py' -v。

实际检查退出 0，artifacts_valid=true；15 项针对性测试通过。工具明确 scope=local_mobile_artifact_identity_only，device_install_upgrade、release_signing_lineage、replaykit_or_media_acceptance 均为 not_checked。

## Observations

| 产物 | 实际身份/版本 | 签名与边界 | SHA-256 |
|---|---|---|---|
| Android controller Debug APK | io.github.kingsword09.screenbridge；0.1.0 / code 100 | debuggable=true；apksigner 验签通过；只属于 debug_artifact_only | 7bf2256a2dfd3db2ccc2fbda80b390b196e2263c0d07df017e8fb813dffbb880 |
| Android agent Debug APK | io.github.kingsword09.screenbridge.agent；0.1.0-agent / code 100 | debuggable=true；apksigner 验签通过；独立 package identity 与 source 一致 | 1744bce0ee56f7c19d3091547dee28b7af519dc5760d6e4643569771d1d228b2 |
| iOS IPA | App io.github.kingsword09.screenbridge；Extension io.github.kingsword09.screenbridge.broadcast；两者 0.1.0 / build 100 | 两个 Mach-O 均无嵌入代码签名，包内无签名资源；unsigned；无 embedded.mobileprovision | 87fbdf3ad0186d906751f5594f975e365d32db9536188ca7705d9ffad60dbad4 |

两个 APK 的实际证书 SHA-256 相同：9ec4029b31e5cc3ad9e4630cdf0e532f3888c8314995d755540aaf3cdac27069。该值只是本次 Debug 产物的公开证书摘要，不是已支持发行版本的 release signer，也不能据此宣称用户设备可原位升级。

IPA 的 NSExtensionPointIdentifier 为 com.apple.broadcast-services-upload，RPBroadcastProcessMode 为 RPBroadcastProcessModeSampleBuffer，principal class 为 BroadcastUploadHandler；App/Extension 版本与源声明相同。静态库已成功链接或 metadata 正确都不能证明共享容器/Keychain entitlement 在设备上被合法 provision，仍需真实签名后实测。

## Remaining acceptance

Windows installer/macOS app/pkg 的实际 release 身份与签名，Android 已支持 release signer，iOS 合法签名/provisioning，所有平台的前一受支持版本安装升级、配置保留与回滚路径仍未由本检查覆盖。真实 tag runner 产物应重新执行检查并记录其自身 hash；当前本地文件结果不能移用于未来重建的文件。
