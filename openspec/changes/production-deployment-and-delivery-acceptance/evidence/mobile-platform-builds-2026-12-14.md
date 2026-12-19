# 2026-12-14 Android 与 iOS 当前源码本地构建复验

观察窗口：2026-12-14 06:58–07:08 UTC。源码基线 HEAD 为 `abc37f2`，当时工作树含204条已跟踪修改/未跟踪路径；产物绑定各自 SHA-256，不声称是可发布或已冻结候选。

## Android controller 与 agent

`tools/build-android.sh` 成功：使用 Rust stable 为 `aarch64-linux-android` 与 `x86_64-linux-android` 编译 mobile FFI；Gradle 9.9.2 在 `--dependency-verification=strict` 下运行 Controller/Agent Debug unit tests、组装两个 Debug APK；合并 Manifest 权限检查、APK 文件/native ELF清单、native来源映射与 DEX归属检查均通过。Gradle 本轮显示90 actionable tasks（14 executed、76 up-to-date）。

JUnit XML 汇总：

| Android flavor | 测试 | failures | errors | skipped |
|---|---:|---:|---:|---:|
| Controller Debug | 55 | 0 | 0 | 0 |
| Agent Debug | 55 | 0 | 0 | 0 |

新 APK 的身份只读检查和哈希：

| Flavor | Application ID | Version / build | Debug APK SHA-256 | 签名检查 |
|---|---|---|---|---|
| Controller | `io.github.kingsword09.screenbridge` | `0.1.0` / `100` | `423e821531644dfc029bcf0ace7afd34c2537dc9469eb53fa1a765fbfc669fb4` | 签名结构通过；仅 Debug signer |
| Agent | `io.github.kingsword09.screenbridge.agent` | `0.1.0-agent` / `100` | `4e20f2a21da694d692200227260c96639617805b351b8051c5789c42a189aec9` | 签名结构通过；仅 Debug signer |

只读 `tools/inspect_mobile_artifacts.py` 返回 `artifacts_valid=true`、metadata `matches_source`。这不能证明既有 Release signer 血缘、设备安装/升级或真实媒体采集。新增 APK 清单记录全部125个 ZIP成员并核验8个 native library ELF load alignment 与 ZIP offset 均满足16 KiB页对齐。Rust `libscreenbridge_mobile.so` SHA-256分别为 arm64 `367b672697c7c0299666fb7b9c8ce676fb5725d66cccf94d3f3c73a7ea5863d4`、x86_64 `718e48df5c829a62535f7329b4cf80c70ac6ab6aadfaabafee33b0be5c783591`。APK native-source mapper 把四个不同 ABI/library 字节哈希绑定到 Rust target source inventory 或 SHA-256精确匹配的 AndroidX AAR成员，覆盖两个 flavor 的包实例。Gradle runtime inventory 为85个组件、170个唯一变体/工件文件、许可证元数据 pending 0；其缓存工件 provenance 与法律许可仍未由此获批。

## iOS Simulator App 与 Broadcast Extension

- `tools/test-ios-broadcast.sh`：51 checks 通过，范围为 synthetic pixels、真实 VideoToolbox 和 fixture host；不调用 ReplayKit、不读 Keychain、不采集屏幕。
- `tools/build-ios.sh --skip-ffi`：XcodeGen 与 Xcode 26.2 iOS Simulator Debug App+Broadcast Extension build 成功，显式 `CODE_SIGNING_ALLOWED=NO`；复用已存在的 FFI xcframework，未重建 device staticlib、未签名/安装，也未启动 simulator、系统 picker 或广播。

## 验收边界

Android 本轮没有 adb 安装、启动 Agent、请求 MediaProjection 或连接 Mac viewer。iOS 本轮没有安装 App/Extension、请求 ReplayKit 授权或启动广播。Debug APK、unsigned Simulator build、VideoToolbox fixture 和 Rust/Gradle本地测试均不替代真机授权、v3端到端会话、实际显示呈现、功耗/热测试、Release签名或上一支持版本升级；它们补充本机跨平台构建和测试证据，production 5.1/4.2 与 mobile-host 2.2/3.1/3.2/4.1 保持待验收。

## Android Release APK assembly without a release key

Later on 2026-12-14, Gradle `:app:assembleControllerRelease :app:assembleAgentRelease --dependency-verification=strict` completed successfully in 97 tasks (26 executed, 71 up-to-date). The local release-keystore property files and configured keystore environment entries were absent. `tools/package-android.sh --skip-ffi` therefore refused its signed packaging step before writing to `dist`; direct Gradle output is explicitly named `*-release-unsigned.apk`.

| Flavor | Application ID | Version / build | Unsigned Release APK SHA-256 | Size |
|---|---|---|---|---:|
| Controller | `io.github.kingsword09.screenbridge` | `0.1.0` / `100` | `f8362c42529387320c75d7a4d3ef49dfdb8311c31dd594c1be8c42460de22418` | 22,390,873 bytes |
| Agent | `io.github.kingsword09.screenbridge.agent` | `0.1.0-agent` / `100` | `6c055a8764475e89cff1229ce83e1c0ddc40c47e3299710c3cc2b05f7cd0f05b` | 38,283,129 bytes |

`aapt2 dump badging` confirmed these metadata values match the source contract. `tools/inspect_mobile_artifacts.py` classified both packages as `apk_signature_missing`; no certificate was inferred. `tools/inventory_android_apk.py` found 125 ZIP members and four native libraries in each APK; all eight native ELF segments and ZIP offsets passed 16 KiB alignment. `tools/map_android_apk_native_sources.py` precisely mapped all four distinct native library byte hashes to the locked Rust target source inventories or an exact-hash AndroidX AAR member for both flavor instances. `tools/map_android_dex_classes.py` recorded descriptor-name-only attribution:

| Flavor | Defined classes | Gradle class-name matches | Project compile-output name matches | Unattributed |
|---|---:|---:|---:|---:|
| Controller | 17,091 | 12,032 across 63 components | 201 | 4,858 |
| Agent | 17,096 | 12,032 across 63 components | 204 | 4,860 |

DEX name matches do not prove bytecode equivalence or full source provenance. These unsigned packages are not installable release candidates; the source runtime still cannot be promoted because established release signing, device upgrade, actual media paths, and full source/binary provenance are unverified. No release APK was copied to `dist`, installed, or run on a device.

Release APK inventory and source attribution were collected at 2026-12-14T07:39–07:42Z from those two unsigned Gradle release outputs. Controller SHA-256 `f8362c42529387320c75d7a4d3ef49dfdb8311c31dd594c1be8c42460de22418` (22,390,873 bytes), package `io.github.kingsword09.screenbridge`, version/build `0.1.0/100`; Agent SHA-256 `6c055a8764475e89cff1229ce83e1c0ddc40c47e3299710c3cc2b05f7cd0f05b` (38,283,129 bytes), package `io.github.kingsword09.screenbridge.agent`, version/build `0.1.0-agent/100`. `aapt2` metadata matched the source contract. The updated `tools/inspect_mobile_artifacts.py` now classifies both as `apk_signature_missing`; its 17 fixture/source tests pass. The established signing-properties file and signing environment values were absent, and `tools/package-android.sh --skip-ffi` refused before copying any asset to `dist`.

`tools/inventory_android_apk.py --build-type release` found 125 ZIP members and four native libraries per APK; all eight ELF load alignments and ZIP data offsets passed the 16 KiB check. `tools/map_android_apk_native_sources.py` exactly mapped the four unique native library hashes in both flavors to the locked Rust target source inventories or exact-hash AndroidX AAR member. `tools/map_android_dex_classes.py` recorded name-only attribution:

| Flavor | Defined classes | Gradle class-name matches | Project compile-output name matches | Unattributed |
|---|---:|---:|---:|---:|
| Controller Release | 17,091 | 12,032 across 63 components | 201 | 4,858 |
| Agent Release | 17,096 | 12,032 across 63 components | 204 | 4,860 |

The class-name map does not prove DEX bytecode equivalence or complete provenance. The Release outputs are unsigned; publish, install, and update acceptance remain pending the established release signer and controlled devices.

The sanitized machine-readable summary is [android-unsigned-release-build-2026-12-14.json](android-unsigned-release-build-2026-12-14.json); it binds the APK hashes and sidecar report hashes without embedding machine paths or signer secrets.

## Current iOS FFI XCFramework rebuild

At 2026-12-14T07:46Z, `tools/build-ios-ffi.sh` rebuilt the `screenbridge-mobile-ffi` Rust static library with the installed stable toolchain for `aarch64-apple-ios` and `aarch64-apple-ios-sim`, then replaced the generated `mobile/ios/Frameworks/ScreenBridgeMobileFFI.xcframework`. Xcode 26.2 `tools/build-ios.sh --skip-ffi` subsequently consumed that rebuilt XCFramework; the Simulator App+Broadcast Extension build succeeded with code signing disabled.

| Slice | Architecture | Static library SHA-256 |
|---|---|---|
| iOS device | arm64 | `93e4d47ac04e062d3f94b54a2fac734ce4b3629ebaecf9e328a3a6a4e5ef34e6` |
| iOS simulator | arm64 | `f824ae91d497b30c89c483ce484cff872b8e790c76c6af1dc26759a2c8eb3307` |

`xcrun lipo -info` reported arm64 for each slice, and the static libraries embedded in the XCFramework have the same respective hashes. This is a fresh device-target Rust library build plus an unsigned simulator integration build; no IPA/archive was produced, no signing identity/profile was used, and no app was installed or launched on iPhone or Simulator. It does not verify the ReplayKit system picker, broadcast lifecycle, actual host-stream reception, App Group/Keychain runtime access, release signing, or distribution.
