# Android/iOS 当前本机回归与 Android APK 身份复核

观察时间：2026-12-14T19:49Z（上海时间 2026-12-15 03:49）。源码 HEAD `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`，工作树 dirty；不是冻结候选或 CI run。

## Android 当前 Debug 候选

- `tools/build-android.sh` 最初在离线 Rust source inventory 阶段因缓存缺少锁定 crate `simd_cesu8 1.2.1` 而失败。`cargo +stable fetch --locked --target aarch64-linux-android` 按 lockfile 下载该 crate 后重跑，完整脚本 exit 0；lockfile 未由 fetch 改写。
- 双 ABI `mobile-ffi` release `.so` 构建成功：arm64 SHA-256 `9dea68c980381634b8e849c9673159e2422b316283ecacccd879c45a98d3521e`；x86_64 SHA-256 `15d4e9ea344b73d2d96d700b20fd53e1c073ba1f74691b8063521039cab73949`。
- `testControllerDebugUnitTest` 与 `testAgentDebugUnitTest` 使用 `--rerun-tasks --dependency-verification=strict --offline` 强制执行：各55项、0 failure、0 error、0 skipped。随后 `tools/build-android.sh` 的 Gradle 任务为 up-to-date，双 flavor APK assembly 与权限隔离门禁成功。
- APK inventory：controller/agent 各1个包、共8个 native 成员实例，均满足16 KiB ELF/ZIP对齐；85个runtime组件、170个解析产物、license metadata pending为0。Rust source inventory 对 arm64 与x86_64各278个 package分别生成并完整性复验；native-source binding 对4个独立native路径/哈希全部精确匹配。
- 新 controller Debug APK：application ID `io.github.kingsword09.screenbridge`、version `0.1.0`、build 100、签名仅为Debug artifact；SHA-256 `58f0a1cdb706a77f0381ba4293a11ff63b347e776ad8dc501c5336445bef4bfd`。
- 新 Agent Debug APK：application ID `io.github.kingsword09.screenbridge.agent`、version `0.1.0-agent`、build 100、签名仅为Debug artifact；SHA-256 `49edd70a9622e3105f9e3526448c9f5c0a9b04842ef7f3cd928a80944bc8ec8c`。只读 identity inspector 对两包返回 `artifacts_valid=true`，但将 signer scope 标为 `debug_artifact_only`。

在本次重建前最近一次 HUAWEI 只读观察（19:12Z）看到的已安装 Agent SHA 为 `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`，不同于本次新包。此构建/测试过程没有安装、启动或授权设备；19:55Z 的后续 ADB 枚举中 HUAWEI 已不在线，因此其当前安装版本未知，不能断言后来是否由其他方式更新。没有本次候选的新媒体数据；历史媒体数据不转绑到本次哈希。Android Release signer 和受支持 Release 升级仍未验收。

## iOS 当前本机构建

- `tools/test-ios-broadcast.sh`：55项合成像素、VideoToolbox 与 fixture host checks 通过。
- `tools/build-ios.sh --skip-ffi` 使用 Xcode 26.2 成功构建 unsigned iOS Simulator App 与 Broadcast Extension。
- 没有启动模拟器/系统 Broadcast picker、ReplayKit 或 iOS 真机，没有签名、安装或验证 App Group/Keychain provisioning；上述结果只证明当前 Simulator build 与 fixture。

Gradle `--rerun-tasks` 输出了既有 Kotlin `runCatching` 结果未使用及 Compose 旧式 `TextField`/Transformation API deprecation warnings；没有 warning 被当成 test failure 或签名/设备证据。

## 发布验收边界

当前新 APK 是本地 Debug package，不证明正式签名者、可信产物来源、安装升级或媒体运行。Windows 原生 build/test、远端 CI、iOS Development signing/provisioning、Android Agent 当前候选实机媒体、跨设备连接、公开网络及独立安全审阅仍 pending。
