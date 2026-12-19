# 2026-12-15 当前发布准备度快照

记录时间：2026-12-14T19:07Z（上海时间 2026-12-15 03:07）  
源码 HEAD：`abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`；工作树含未提交改动，候选未冻结。  
范围：本机 macOS Rust 测试、当前本地安装包只读身份检查及静态公网配置预检。远端 CI、真实设备、兼容 endpoint 和公网会话没有在本次快照中通过。

## 决策

**整体状态：pending，不可发布。** OpenSpec 未归档路线图为 58/85 项完成。此报告更新状态，不代表全矩阵完成；production 5.3 继续 pending。

## Readiness matrix

| 层级 | 状态 | 本次观察 | 未满足条件 |
|---|---|---|---|
| CI、构建与测试 | partial | macOS release 测试：Core 123、RDP connector 43、UI 21（1 项既有 live-update 测试 ignored）、desktop viewer 29 项通过；desktop/mobile identity inspector 与 fixture 测试 42 项通过。OpenSpec strict 10/10、`git diff --check` 通过。 | 这是 dirty 本机工作树结果，不是关联冻结候选的远端 CI。Windows GNU 交叉检查只编译测试源；本次没有运行 Windows 测试，iOS/Android 远端 CI 也未执行。 |
| 产物完整性与身份 | partial | 当前 macOS arm64 App/PKG 元数据、payload 和哈希匹配，App 为 ad-hoc、PKG unsigned。Android Debug 双 flavor 元数据和签名结构有效但仅 Debug signer；两个 Release APK 因 `apk_signature_missing` 被拒。iOS IPA 是 metadata 匹配的 unsigned 包，未含 provisioning profile。详细 SHA 见[当前本地产物复核](current-local-artifact-identity-2026-12-14-1905z.md)。 | 当前 Windows ScreenBridge PE/setup 缺失；Android Release signer、macOS Developer ID 发布链、iOS Development provisioning 和完整 CI release manifest 均未验证。unsigned 或 Debug 包不可作为正式发行证据。 |
| 真实设备与媒体 | partial | 此次只读复核没有安装/启动设备或测量媒体。此前 Android Debug 同版本刷新记录仅验证候选 Debug 包刷新边界；Mac self-test 最近因获准 bundle/TCC 前置条件不满足而 skipped。 | 当前 APK 的新真机被控观测、iOS ReplayKit 真机生命周期、4K@60、1440p/1080p 高刷、30 分钟热稳定和 AV1 兼容硬件对照仍未完成。离屏与 fixture 数据不计为实机通过。 |
| 真实兼容 endpoint | pending | 当前只保留之前的无凭据端点探测记录；本次未发起 RDP/RFB 协商。RDP 产品入口与内嵌 Apple RFB 继续关闭；macOS 系统 viewer handoff 不报告 ScreenBridge Connected。 | Windows Pro/Server RDP 的 NLA/TLS/证书/首帧/输入，以及受控 Mac 的真实 RFB 安全类型、身份提示、全会话加密、授权/错误凭据、锁屏与断线均未验收。 |
| 公网部署与 direct/relay | pending | 本次 `python3 deploy/connectivity/preflight.py` 返回 `ready=false`、scope=`static_configuration_only`、外部 DNS/HTTPS/WSS/TURN/ICE session=`not_checked`。Compose 文件和必需端口声明通过；operator env、必需地址/密钥及实际证书输入未满足。 | 没有操作员控制的公网主机、DNS、证书和 TURN secret；没有两个不同网络的真实 peer、public ICE direct/TURN-only 会话或生产 restart/recovery。未部署或触达公网。 |
| 安装与升级 | partial | 仅有此前 Android 同 Debug signer/version 的刷新记录；本次只读检查了文件身份。 | Windows/macOS/Android/iOS 从上一受支持发行版到候选的真实安装、配置/设备列表保持、权限/签名迁移、卸载/回滚都未完成。 |
| 运维恢复与轮换 | partial | 真实隔离 Caddy/coturn/signaling 的证书 old→new→rollback 与 TURN secret 轮换有既有本地验收记录。 | 这些不证明生产服务恢复、公开 DNS/ACME 自动续期、外部告警投递或生产 direct/relay session。 |
| 独立安全审阅 | pending | [安全审阅包](../../../../docs/security-review-package-v1.md)及依赖/威胁边界资料已准备。 | 尚无非本实现作者的审阅者、审阅范围、发现严重度和修复/接受决定；内部测试和资料整理不等于独立审计。 |

## 外部依赖与下一步证据

- 运维人员提供并控制生产主机、DNS、有效 HTTPS/TURN 证书、外部 IPv4 与共享密钥后，才能运行真实公网 preflight、WSS/TURN、direct/relay 和 restart/recovery 验收。
- Windows 原生 runner 与当前 ScreenBridge EXE/setup、Android 既有 Release keystore、iOS 匹配 Development identity/profile、受控 Windows/macOS/Android/iOS 设备或 VM 仍缺。
- 受控高分辨率/高刷新 host/viewer、兼容 RDP/Apple endpoint，以及非本实现作者的独立审阅者仍缺。

所有未取得的设备、签名、endpoint、公网与独立审阅结果继续保持 pending。新证据需绑定同一冻结候选版本和实际环境；不能把本机 build、历史 CI、合成测试或旧 Debug 数据转作这些门槛的通过证明。

## 2026-12-14T19:39Z 交叉构建增量

在 macOS 上用一次性 Zig/LLVM wrappers 对当前 dirty worktree 运行 Windows GNU `cargo check --tests`：RDP connector 与完整 desktop client 源码/测试均通过编译，包含 candidate Win32 renderer/window。该检查没有链接/执行 Windows 测试、生成安装包、运行 Windows UI 或连接 RDP endpoint；并有候选 viewer/window dead-code warnings。详情见[独立交叉编译记录](../../compatibility-protocol-connectors/windows-gnu-cross-check-2026-12-14-1939z.md)。这增加一项目标源码构建证据，但不提升 Windows 原生 CI、artifact identity、endpoint、设备或总体发布 readiness 状态。

## 2026-12-14T19:49Z 移动本机回归增量

Android `tools/build-android.sh` 在按当前锁文件补齐本地缓存缺少的 `simd_cesu8 1.2.1` 后完整通过；controller/agent Debug 单测随后以 `--rerun-tasks` 各执行55项且无失败。新 Debug APK 签名仅为 Debug artifact，详细哈希见[移动本机验证记录](mobile-local-validation-2026-12-14-1949z.md)。iOS Broadcast fixture55 checks及unsigned Simulator App+Extension build通过。没有设备安装/升级、Android MediaProjection、iOS ReplayKit/签名或远端 CI；发布 readiness 和 5.3 仍 pending。

## 2026-12-14T20:11Z Android 新设备安装增量

Xiaomi 2107119DC/API34 在此前没有 ScreenBridge Agent 的情况下，已安装本机 Debug Agent 并成功启动 MainActivity；只读安装后 base.apk SHA 与本次候选 `49edd70a9622e3105f9e3526448c9f5c0a9b04842ef7f3cd928a80944bc8ec8c` 一致。该设备首次安装不是从上一受支持版本升级；MediaProjection/Agent 前台服务均未启动，未连接 viewer、未采集屏幕。首次系统安装确认被取消，用户随后明确要求重试后才经标准 ADB 安装成功。详情见[安装/启动记录](../../mobile-controlled-host-assessment/android-xiaomi-agent-install-launch-2026-12-14-2009z.md)。production 4.3 及发布 readiness 继续 pending。

## 2026-12-14T20:28Z Agent 凭据呈现安全修复与设备更新

Agent 屏幕不再默认展示连接密码；录屏启动流程先提交遮罩帧，并在 system consent 前清除仍匹配的本 Agent 剪贴板副本，已共享时隐藏显示/复制控件。新增 helper 测试随 Controller/Agent 各57项 Debug 单测通过。Xiaomi真机更新到新 Debug SHA `10b473eb9e143a42fee304438584c940938a5f7e515b63c6d667be93eb27a7c0`并成功启动 MainActivity；MediaProjection与Agent服务仍 inactive，未有媒体/网络观测。详细范围见[设备与安全修复记录](../../mobile-controlled-host-assessment/android-agent-credential-capture-safety-2026-12-14-2028z.md)。

## 2026-12-14T21:56Z 本机交付和设备准入跟进

源码 HEAD 仍为 `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`，工作树未冻结。细节及逐命令范围见[本机跨平台与直连复验](screenbridge-local-validation-2026-12-15-2156z.md)。

| 层级 | 当前状态 | 最新证据与未满足条件 |
|---|---|---|
| CI、构建与测试 | partial | 当前 dirty worktree 的 Rust workspace **252 项通过、1 项既有 ignored**；Android Controller/Agent Debug 单测各57/57（`--rerun-tasks`实际执行），iOS Simulator App+Broadcast Extension build与fixture55、tools168、connectivity53、OpenSpec strict10/10通过。没有绑定当前 dirty HEAD 的远端 CI；Windows GNU仍是交叉编译而非原生测试。 |
| 产物完整性与身份 | partial | 最新 Android Debug APK元数据/签名结构通过，但 signer scope 仅 Debug；Mac 0.5.0 App为ad-hoc、PKG unsigned；iOS 0.1.0/build100 App+Extension元数据匹配但IPA unsigned且无profile。`release_identity.py`源码规则36项通过，但其 scope=`source_configuration_only`，不能提升上述产物身份。未发现绑定当前工作树的 Windows ScreenBridge PE/setup。 |
| 真实设备与媒体 | partial | Xiaomi 2107119DC/API34安装包仍与 Agent Debug SHA `10b473eb…27a7c0`相符；MediaProjection/host service inactive、PROJECT_MEDIA默认ignore。本轮没有录屏授权/采集/viewer。Xcode列出已配对、booted的 iPhone 26.5，但 DDI tunnel disconnected；Apple Development identity/profile均为0。4K/高刷、ReplayKit与升级矩阵未通过。 |
| 真实兼容 endpoint | pending | 当前没有新的认证或桌面会话。Windows RDP 与 Apple RFB endpoint仍无本轮真实NLA/RFB安全类型、首帧/输入证据，产品入口保持fail-closed。 |
| 公网部署与 direct/relay | pending | fresh `preflight.py` 结果 `ready=false`、scope=`static_configuration_only`、external DNS/HTTPS/WSS/TURN/ICE=`not_checked`；缺 operator `.env`、有效服务名/URL、公网 IPv4、TURN secret及实际证书，Compose端口声明通过。当前 internal coturn relay/PAKE probe 另已验证 nominated relay 与加密合成 payload，见[relay/PAKE跟进](local-coturn-relay-pake-followup-2026-12-15-2257z.md)，但不覆盖公网。HEAD、脚本SHA与脱敏检查项见[current preflight follow-up](current-production-preflight-followup-2026-12-15-2156z.json)。没有部署或访问公网。 |
| 安装与升级 | partial | Xiaomi Debug覆盖安装及包一致性已记录，但不是上一受支持 Release版本升级；没有验证配置/设备列表迁移、release signer lineage或跨平台卸载/回滚。 |
| 运维恢复与轮换 | partial | disposable Compose、真实本地 coturn 共享密钥轮换，以及 Caddy/coturn/signaling TLS old→renewed→rollback 演练均通过；默认600秒凭据生命周期也已在本地真实 coturn 中等待并验证旧凭据401、新凭据成功，见[600秒轮换记录](local-turn-rotation-expiry-2026-12-15-2250z.md)。这不是生产公网重启、外部 DNS/ACME、外部告警或两个网络的 direct/relay验收。 |
| 独立安全审阅 | pending | 安全审阅包及依赖清单已准备，但尚无非实现作者审阅者、严重度与修复/接受决定。 |

因此整体仍 **pending，不可发布**，production 5.3 保持未完成；本机自动化和元数据检查不能替代缺失的原生 runner、设备、签名、endpoint、公网与独立审阅证据。

## 2026-12-14T22:24Z 本地运维恢复跟进

当前 Docker Engine 27.5.1 / Compose v5.8.0 的 disposable stack `local_stack_smoke.py --restart-checks` 全部通过：signaling health、Caddy TLS/WSS 101、coturn STUN readiness、错误 secret 拒绝以及 signaling restart/force-recreate 的 ephemeral-state 丢弃和新房间恢复。结果 scope 为 `local_service_readiness_only`，恢复耗时 3324/10297 ms 只代表本机观察，见[脱敏跟进记录](local-stack-recovery-followup-2026-12-15-2224z.md)。公网 DNS/WSS、TURN allocation、ICE/PAKE、生产部署和外部告警仍为未验证；该跟进不改变 readiness 的 pending 结论。
