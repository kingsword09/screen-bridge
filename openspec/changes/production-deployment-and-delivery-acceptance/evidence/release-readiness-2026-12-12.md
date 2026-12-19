# 2026-12-12 发布准备度快照

## Decision

**整体状态：pending；完整发布矩阵未通过，候选未冻结。** 本记录推进 task 5.3 的证据汇总，不完成 task 5.1、5.2 或 5.3，也不改变任何任务复选框。

观察时分支为 codex/self-hosted-connectivity，HEAD 为 829ea1a7fd872d705d9794ce0bc5ec7f8b9e9eadfb7b76e29b52635fbd3f9b46，工作树含多个未提交实现与文档。下列本地构建来自开发工作树，不是该 HEAD 的干净 release-tag 产物；不能据此将 HEAD 或远端发布标记为完整通过。正式候选需要冻结 commit/tag 后重新构建、生成实际 release manifest 并复核全部门槛。状态规则见 [发布准备度记录 v1](../../../../docs/release-readiness-v1.md)。

## Automation and CI

| 检查 | 状态 | 已有证据与范围 | 尚缺条件 |
|---|---|---|---|
| 历史 Android CI | pass，限历史提交 | 重新读取 GitHub API 确认 run [48813831337](https://github.com/kingsword09/screen-bridge/actions/runs/48813831337) completed/success；workflow_dispatch，2026-12-11，head 9483f14ddc7a0f0548dd89e974d564b5ff01da8972b5e25c5ee078c600ceb335 | 不覆盖当前未提交代码；候选版本仍需对应 run |
| 历史 iOS CI | pass，限历史提交 | 重新读取 GitHub API 确认 run [48721135634](https://github.com/kingsword09/screen-bridge/actions/runs/48721135634) completed/success；workflow_dispatch，2026-12-11，head 010785cd1a8f525013a74972396cb7e25fa0f13547e4b8e80363e22dc09b53e3 | 不覆盖新 ReplayKit 视频链路；候选版本仍需对应 run |
| 当前工作树全平台远端 CI | pending | 本地有修改后的三个 workflow，尚无本快照候选版本的统一 CI run | 冻结并提交后，在 Windows/macOS/Android/iOS runner 执行并附实际 head SHA |
| macOS 本地 release | partial | 本地 Mac arm64 可执行文件存在；交接记录载明 cargo +1.100.1 build --release -p screenbridge 与 workspace release check 通过；独立读取本文件的架构/签名与哈希见下表 | 不证明 pkg、Developer ID/notarization、安装升级或完整跨机桌面矩阵 |
| Windows 本地交叉检查 | partial | [交接记录](../../../../docs/handoff-device-validation.md)载明 core MSVC release check、UI dev-profile check 通过 | 完整 client 缺 MSVC C headers/SDK，release GPUI shader 生成另有限制；无本次 Windows EXE/setup 或设备验收 |
| Android 本地双 flavor | pass，限 Debug 构建 | 读取最终构建日志成功标记：Rust 两 ABI release 完成，controller/agent Debug APK 完成；当前两个 test XML 各45项、0失败/错误/跳过；独立 aapt2 检查版本和 MediaProjection 权限隔离 | Debug 包不证明 release signer、发布 workflow 或升级支持 |
| iOS 本地 App/Extension | pass，限编译/unsigned 打包 | 最终 Xcode Simulator 日志含 BUILD SUCCEEDED；最终打包日志产出 0.1.0/build100 unsigned IPA；独立解包确认 App/Extension 均 arm64、版本匹配且未签名 | 不证明实际共享组 provisioning、安装或 ReplayKit 真机生命周期 |
| iOS 视频 adapter 针对性检查 | pass，限合成 fixture | 本次执行 bash tools/test-ios-broadcast.sh：28 checks；离屏合成像素→真实 VideoToolbox→C fixture adapter | 不调用 ReplayKit、共享 Keychain 或真实 Rust transport，不能算真机或 v3 收流通过 |
| 发布清单与源码身份工具 | pass，限工具行为 | 本次执行 python3 -m unittest discover -s tools -p 'test_release_*.py' -v：24项通过（manifest10、identity14）；源码检查 configuration_valid | fixture 不能替代实际 release-tag manifest、签名/升级验收；工具明确保留 not_checked |

核心、移动 FFI、UI、信令及 internet-transport 的既有测试结果见 [交接记录](../../../../docs/handoff-device-validation.md)与各 change 任务证据。本报告没有重复运行 Cargo 或把这些测试升级为真实公网、兼容 endpoint 或物理呈现验收。

## Local artifact observations

下面仅标识本快照读取到的本地文件，文件重建后需重新采集。仓库 dist 中没有本次 release-tag 的统一 artifact manifest/provenance sidecar，因此 **完整发布资产清单及其 CI/tag 绑定为 pending**。

| 本地文件 | 版本/身份、字节数与 SHA-256 | 实际观察与限制 |
|---|---|---|
| target/release/screenbridge | desktop源码版本0.5.0；22865872 bytes；05b47ed3d9d58f9d21f1c5d661616be8ce30022f26b93b6bfc6379582017e042 | arm64 Mach-O；codesign显示 linker-signed/ad-hoc、TeamIdentifier未设置。不是 Developer ID app/pkg，不证明已授权 bundle 的身份 |
| app-controller-debug.apk | io.github.kingsword09.screenbridge；0.1.0/code100；32367652 bytes；7bf2256a2dfd3db2ccc2fbda80b390b196e2263c0d07df017e8fb813dffbb880 | aapt2未见 MediaProjection FGS权限；apksigner verify通过v2签名；仅Debug变体 |
| app-agent-debug.apk | io.github.kingsword09.screenbridge.agent；0.1.0-agent/code100；52077604 bytes；1744bce0ee56f7c19d3091547dee28b7af519dc5760d6e4643569771d1d228b2 | aapt2确认 MediaProjection FGS权限；apksigner verify通过v2签名；仅Debug变体 |
| screenbridge-ios-0.1.0-unsigned.ipa | App io.github.kingsword09.screenbridge；Extension后缀.broadcast；二者0.1.0/build100；3560160 bytes；87fbdf3ad0186d906751f5594f975e365d32db9536188ca7705d9ffad60dbad4 | 解包与lipo确认二者arm64；codesign确认两可执行文件均未签名；Extension声明RPBroadcastProcessModeSampleBuffer。未检查真实签名entitlements或设备安装 |

两份 Debug APK 的观察到的 signer SHA-256 一致：9ec4029b31e5cc3ad9e4630cdf0e532f3888c8314995d755540aaf3cdac27069。它仅标识本地 Debug signer；与既有正式 Android release signer 的一致性仍为 not_checked。iOS 的实际 provisioned App Group/共享 Keychain、Windows EXE/installer Authenticode、macOS app/pkg 的 release 签名/身份也仍为 not_checked。

## Device and media acceptance

| 平台/路径 | 状态 | 直接证据 | 未完成范围 |
|---|---|---|---|
| BKL-AL20 Android10/API29 → M2 Mac，真实 LAN Wi-Fi 视频 | partial | [设备记录](../../mobile-controlled-host-assessment/android-video-observation-2026-12-12.md)：H.264 800×1600、30fps目标/4000kbps；headless成功接收，原生viewer21采样收到并提交显示层135帧，ready/visible，decoder失败0；停止后MediaProjection=null | 物理显示帧、完整屏幕到屏幕延迟/p50/p95仍unmeasured；供电状态不证明功耗，非持续运动/长时热测试 |
| Android 权限/生命周期 | partial，当前矩阵范围内task2.1完成 | BKL真机授权/显式停止；API35模拟器后台、旋转、系统第二投射撤销与资源释放，见[移动tasks](../../mobile-controlled-host-assessment/tasks.md) | API35撤权不能泛化为HUAWEI ROM真机撤权或其他版本长期后台行为 |
| iPhone12/iOS26.5 ReplayKit | pending | 设备已配对，视频adapter实现/编译见[iOS广播实验](../../../../mobile/ios/BROADCAST-EXPERIMENT.md) | 缺适用于App/Extension及共享组的Development签名；系统开始/停止、异常、后台、真实收流和功耗未验收 |
| Windows↔macOS及同系统桌面矩阵 | pending | 实现与部分既有自动化测试已存在 | 当前版本真实设备、输入/文件/音频/显示器及错误场景仍需逐组合验收 |
| 4K60与1440p120/144、1080p144 | pending | [设备矩阵](../../media-quality-validation/device-matrix-v1.md)和[测量方法](../../media-quality-validation/measurement-methods-v1.md)已定义；Mac同机旧loopback有局部观察 | 同机loopback不算跨设备；当前Mac self-test因测试bundle与已授权身份未对应而skipped，不要求反复授权或重签来绕过。高刷设备与30分钟有线/Wi-Fi/公网持续会话仍缺 |
| AV1/ProRes | partial | [AV1支持研究](../../media-quality-validation/av1-host-viewer-matrix-v1.md)、[ProRes no-go](../../media-quality-validation/prores-interactive-decision-v1.md)已记录 | AV1同条件目标设备性能未测；两者均未接入运行时。研究/no-go不能替代现有codec设备矩阵 |

## Network, operations and compatibility acceptance

| 要求 | 状态 | 已有证据 | 尚缺门槛 |
|---|---|---|---|
| 静态生产配置预检 | pass，限工具；操作员配置not_checked | preflight及fixture验证DNS/URL一致性、证书/私钥/端口/secret存在与脱敏；真实操作员配置未提供时fail closed | 公网DNS/TLS/防火墙、实际部署镜像和端口映射 |
| 本地服务与信令恢复 | pass，限local_service_readiness_only | [本地恢复记录](local-recovery-2026-12-12.md)：health、经验证TLS的Caddy WSS101、coturn STUN、restart/recreate后旧邀请/队列失效与新协商；临时栈清理 | 不证明BuildKit镜像打包、TURN allocation、真实生产主机恢复或端到端PAKE |
| 证书告警/续期/回滚 | partial | [证书fixture记录](local-certificate-checks-2026-12-12.md)与[手册](../../../../deploy/connectivity/CERTIFICATES.md)：到期窗口与中文失败原因，本地TLS stub旧→新→回滚 | Caddy/coturn真实更新、ACME、外部验证、allocation/relay及告警投递仍pending |
| TURN shared-secret轮换 | pending | [恢复手册](../../../../deploy/connectivity/RECOVERY.md)与部署说明提供边界 | 测试/预生产同步切换、旧凭证到期、新allocation与半同步回滚未执行 |
| 真实公网direct与TURN-only | pending | 有本地协议测试；无本候选真实双网络结果 | 操作员公网主机/DNS/证书与两个网络；记录nominated candidate/UI一致、真实PAKE、错误invite与新会话 |
| Windows RDP endpoint | pending；产品入口禁用 | low-level PoC及安全/input测试；[选择记录](../../../../docs/compatibility-protocol-selection.md)明确CredSSP/NLA+strict TLS | 可路由获准Windows Pro/Server，真实证书、认证、首帧、输入、错误凭据与断线；不能用check代替 |
| Apple Screen Sharing endpoint | pending；产品入口禁用 | 历史无凭据探测见Apple security types；用户曾通过系统viewer连接；[选择记录](../../../../docs/compatibility-protocol-selection.md)列明限制 | 实际协商类型及认证后framebuffer/input全程加密未证明；系统launcher为候选，产品尚未实现/验收；不能启用type30明文载荷路径 |

## Upgrade and independent review

| 要求 | 状态 | 已有内容 | 完成条件 |
|---|---|---|---|
| 源码身份配置 | pass，source_configuration_only | 本次release_identity.py返回configuration_valid，覆盖Android独立flavor、桌面身份、iOS双target共享组与链接配置 | 仍须检查实际签名包身份与profile；配置通过不等于升级支持 |
| 四平台上一受支持版本→候选升级 | not_checked | 尚无锁定候选、各平台前一版本及受控安装记录 | 实验验证配置/列表、权限/签名、服务和卸载/回滚；不能原位升级时验证规定迁移路径 |
| 独立安全审阅 | pending | [审阅资料包](../security-review-package-v1.md)已整理威胁边界、证据与限制 | 非本实现作者锁定commit/tag/产物后记录范围、发现、严重度与修复/接受决定；内部代码review不算独立审计 |
| 发布依赖与供应链 | partial | RDP专用license graph有历史检查；各workflow已有manifest工具 | 尚无本候选完整产物级依赖/SBOM与独立审阅结果；正在实现的清单工具未纳入本快照通过证据 |

## Verification of this record

本次独立核验仅执行只读元数据与已授权的本地工具检查：两历史CI run读取、APK aapt2/apksigner、IPA解包/plist/lipo/codesign、本地Mac lipo/codesign/哈希、release工具24项测试、iOS合成fixture28项检查。未重签名、未访问Keychain凭据、未启动屏幕共享、未修改生产服务或执行发布。

正式放行前逐项重审本报告链接的证据，并将当前pending/partial/not_checked门槛补齐或按明确产品决定公开排除。仅生成本报告不能完成完整矩阵。
