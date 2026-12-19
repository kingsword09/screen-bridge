# 2026-12-14 发布准备度快照

## Decision

**整体状态：pending；当前工作树不是冻结的 release candidate。** HEAD 为 `abc37f2`，分支 `codex/self-hosted-connectivity`，含未提交变更；本机结果不能挂作该 commit 的 CI 或正式发行证据。状态定义与逐项门槛见[发布准备度规范](../../../../docs/release-readiness-v1.md)。

全局 OpenSpec 当前为未归档 **58/85 项完成**。五个仍活跃的主路线 change 合计 **27 项未完成**：兼容协议 7/15、媒体 6/11、移动被控 5/9、移动 Mac 触控板 5/6、生产交付 6/15。计数来自各自 `tasks.md`；不表示产品完成百分比。最终矩阵仍不完整，production 5.3 保持 pending。

## Readiness matrix

| 层级 | 状态 | 已有证据 | 仍需的验收 |
|---|---|---|---|
| CI、构建与测试 | partial | 本机 macOS Rust workspace release 回归251项通过、1项既有 live-update 测试 ignored；当前 RDP crate 43/43、release check 及 Windows GNU RDP/full-client `cargo check --tests` 通过。Android Debug controller/agent各55项、unsigned Release variants assembly、iOS 51项fixture与device/simulator FFI XCFramework及Simulator App+Extension build也通过。 | dirty 工作树没有对应的当前 CI run；Windows 原生 runner、签名 package 与跨平台网络/设备矩阵仍缺。`cargo check` 没有运行 Windows 测试；unsigned Release assembly和本机Xcode build不证明签名、设备或公网行为。历史 CI 不覆盖当前改动。 |
| 产物完整性与身份 | partial | 本机 macOS App/PKG 检查见 [current-macos-artifact-identity-2026-12-14.json](current-macos-artifact-identity-2026-12-14.json)：bundle/pkg ID、版本、架构、安装位置与 payload executable hash 匹配，App ad-hoc、PKG unsigned。Android最新Debug APK identity检查为metadata matches source、签名仅Debug signer；当前源码Release Controller/Agent也已assemble、ID/version与源码匹配，但均为unsigned且identity verifier明确报 `apk_signature_missing`。Release APK SHA、APK/native/DEX清单见[本机移动平台构建证据](mobile-platform-builds-2026-12-14.md)。 | 当前工作树没有Windows ScreenBridge installer/PE、Android release keystore/signing lineage、Developer ID发布包或iOS Development profile。iOS当前源码只构建unsigned Simulator App+Extension，没有新IPA。unsigned Release APK和Simulator build不是可发布或可升级产物；缓存文件哈希和部分source inventory不是完整binary provenance/SBOM。 |
| 真实设备与媒体 | partial | HUAWEI BKL-AL20/API29 的历史180.802秒LAN观测绑定旧Agent SHA `3aa7cd1…62d4`；此前Debug刷新安装状态绑定候选 `baa87a60…ae719`。2026-12-14T06:58Z之后本机又重建APK SHA `423e8215…669fb4` / `4e20f2a2…9aec9`，该构建未查询或更新设备状态。DELL U2520DR面板像素为3840×2160，活动UI模式1920×1080@60Hz。 | 2026-12-14 本机 `dist/ScreenBridge.app` self-test 经 Screen Recording preflight 后返回 `skipped`；[新报告](../../media-quality-validation/samples/mac-selftest-2026-12-14-dist-bundle.json)所有媒体指标均为 `unmeasured`。没有新APK的Android媒体观测、桌面4K@60会话、高刷新/持续热测量或AV1真机对照。历史Android数据不得转绑到任何后续APK。 |
| 真实兼容 endpoint | partial | RDP 强制 CredSSP/NLA、严格 TLS、endpoint-scoped pin、凭据隔离与 fail-closed 拒绝路径有本地测试；RDP connector 43 项测试通过，PoC 密码已从环境变量迁移到受限非TTY stdin。 | 最近再探测 Mac RFB 5900 仍连接超时，Windows RDP 3389 TCP 仍超时；没有真实 endpoint 登录、认证后安全类型/载荷加密、画面/输入互通，RDP/Apple 产品入口继续关闭。新结果见[endpoint 复查](../../compatibility-protocol-connectors/endpoint-reachability-followup-2026-12-14.json)，先前可达性与RFB记录保留[旧快照](../../compatibility-protocol-connectors/endpoint-reachability-check-2026-12-14.json)。 |
| 公网部署与 direct/relay | pending | 最新本地静态预检为 `ready=false`、scope=`static_configuration_only`；本地 Caddy/coturn/signaling 的证书轮换、TURN 凭据轮换及隔离 relay-only 会话均有单独记录。本轮又在同机环境完成7次 wildcard ICE direct probe，并对原 signaling/PAKE/direct 集成测试累计执行7次且全部通过，详见[direct path 复验](local-direct-path-recheck-2026-12-14.json)与[追加重复记录](local-direct-signaling-stability-followup-2026-12-14.json)。 | operator `.env`、有效公网 DNS/IPv4、生产证书与 TURN secret 未提供；没有公网部署、两个不同网络的真实 peer、public ICE direct/relay、生产重启恢复或外部告警投递。此前一次本地 wildcard `finish_offer` 失败的根因仍未知；同机结果不证明公网行为。见[当前预检复跑](current-production-preflight-2026-12-14-rerun.json)。 |
| 安装与升级 | partial | Android 在 HUAWEI 上完成同 Debug signer/version code 的原位刷新及合成 app-private sentinel 保持检查。 | 这不是上一支持发行版升级或 release 签名迁移；Windows、macOS、iOS 与 Android Release 设备/VM 升级、配置/设备列表保持和回滚路径均未完成。 |
| 运维恢复与轮换 | partial | Disposable Compose 的健康/重启验证、隔离部署中的 TURN shared-secret 轮换和本地真实 Caddy/coturn 旧→新→回滚 TLS 检查均通过；步骤与脱敏结果已归档。 | 生产主机恢复、真实公网信令重启后的新会话、ACME 自动续期与外部到期告警投递尚无证据。 |
| 独立安全审阅 | pending | [安全审阅包](../../../../docs/security-review-package-v1.md)、Android DEX/native 归属和 dependency inventory 已备有内部材料。 | 未有非本实现作者的审阅者、锁定版本、发现/严重度或修复/接受结论；部分依赖来源与完整 SBOM、发布签名 provenance 仍未完成。内部测试与材料整理不等于独立审计。 |

## 本机证据索引与发布边界

- Android 当前安装身份和 MediaProjection 只读状态见[设备快照](../../mobile-controlled-host-assessment/android-device-readonly-status-2026-12-14-post-refresh.json)；新 Debug 包没有新的屏幕共享观测。历史 LAN 测量仍只适用于其原始 APK 哈希。
- 本机 media self-test 使用存在的 `dist/ScreenBridge.app`，未发起系统授权；preflight 拒绝后返回 exit 2，媒体 host、屏幕采集和 viewer 路径均未启动。测试前已有 `selftest.log` 与 `selftest-telemetry.jsonl` 在执行后按原 SHA-256 恢复。更完整的设备边界见[媒体路线图复核](../../media-quality-validation/evidence/media-roadmap-2026-12-14.md)。
- 当前生产 preflight 的证书有效期参数检查通过只说明阈值参数合法；缺少 operator 环境、证书与公网地址的检查仍失败，不能推断公网服务状态。该次运行绑定 191 个 dirty worktree 路径与 preflight 源码哈希，未读取 secret、未部署或启动服务。
- 本报告只更新 readiness 记录，不冻结候选、不声明支持范围完整，也不将 loopback、内部服务、模拟器或 fixture 结果升级为实机/公网通过。production 5.3 和最终 release readiness 继续 pending。
- 2026-12-14 最新 Android 只读状态：HUAWEI BKL-AL20 当前安装 Agent SHA-256 仍为 `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`，versionCode100，MediaProjection=null，Agent MainActivity 前台；没有安装/覆盖/启动/停止或授权。Xiaomi 2107119DC 未安装 ScreenBridge Agent。该状态不产生新的媒体或升级证据，详见[设备只读复核](../../mobile-controlled-host-assessment/android-device-readonly-status-2026-12-14-latest.md)。
- 2026-12-14T12:15Z 对 HUAWEI BKL-AL20 再做只读身份复核，结果仍是安装 `baa87a60…ae719`、versionCode100、MediaProjection=null；本机更新后的 Debug APK `4e20f2a2…9aec9` 尚未在设备上观察到。没有更改设备或打断前台会话；因此不把历史 Android LAN 媒体数据转绑到新候选，也不将这次核验算作新媒体/升级验收。详见同一[设备快照](../../mobile-controlled-host-assessment/android-device-readonly-status-2026-12-14-latest.md)。
- 2026-12-14 RDP PoC 凭据入口 follow-up：拒绝旧密码环境变量，非TTY stdin 仅接受至多4096字节并用 `Zeroizing` 清理本地输入缓冲；`cargo +1.100.1 test --release -p screenbridge-rdp-connector --locked --offline` 43/43通过，release `cargo check` 通过。集成边界只测本地拒绝连接、诊断脱敏和输入解析，不连接/认证真实 Windows endpoint；stdin 上游保护、独立安全审阅及 release readiness 仍 pending。
- 2026-12-14T06:01Z 外部依赖复查：`rex hosts check --json` 仍报告 BFS-windows SSH 身份认证失败，server-node 未找到 Rex；没有索取/尝试新凭据或安装远端 runner。相同时间运行的 production preflight 返回 `ready=false`、scope=`static_configuration_only`，默认 operator `.env`、有效 DNS/WSS/TURN 地址、公网 IPv4、shared secret 与证书材料缺失；Compose 文件/端口声明通过。没有部署或触达公网 endpoint，5.1/2.1/2.2/2.3/3.1/3.3 仍 pending。
- 2026-12-14T06:21Z 兼容 endpoint 无凭据复查：受控 Mac RFB 5900 再次 connect timeout，脱敏安全类型 probe 结果为 [apple-rfb-probe-2026-12-14-0619.json](../../compatibility-protocol-connectors/apple-rfb-probe-2026-12-14-0619.json)；已登记 Windows RDP 3389 的 TCP connect 失败，未发送 RDP negotiation/application data。没有登录、请求画面或启动会话；两个结果都不支持推断远端服务/防火墙状态。1.1/1.2、3.1、4.2 与生产跨网络验收继续 pending。
- 2026-12-14T06:28Z 当前 dirty 源码 Windows GNU 交叉检查：RDP connector 与完整 desktop client 的 `cargo check --tests` 均通过；这只检查目标代码及测试源码，不链接或运行 Windows 测试。Windows 原生 runner/MSVC SDK 和真实 RDP/Mac endpoint 仍缺，release-ready 状态不变；详细范围见[交叉检查记录](../../compatibility-protocol-connectors/windows-gnu-cross-check-2026-12-14.md)。
- 2026-12-14T06:58Z Android+iOS 本机构建复验见[带哈希记录](mobile-platform-builds-2026-12-14.md)：Android两flavor各55项、无失败/跳过，Debug APK身份元数据匹配源码但仅Debug签名；iOS Simulator App+Extension和51项fixture通过，当前没有新IPA或签名。构建脚本不安装/启动移动应用，不触发屏幕采集；这些本机结果不能充当远端CI、实机、release签名或升级证据，5.1/4.2继续pending。
- 2026-12-14T08:20Z 当前本机工具回归：`tools` 157项、`deploy/connectivity` 53项通过，覆盖发布身份、unsigned APK签名缺失分类、APK/DEX/native inventory、媒体测量和生产预检边界。工具回归不构成远端CI、实际签名、设备、兼容endpoint或公网会话证据；5.1/5.2/5.3仍按矩阵保持pending。

## 2026-12-14T10:02Z 供应链与 readiness 追踪更新

- 当前 dirty 工作树的 `tools` 全量回归为 **163 项通过**；`actionlint -ignore SC2046`、Docker Compose `.env.example` 静态配置检查、`openspec validate --all --strict`（10/10）和 `git diff --check` 通过。它们仍不是关联当前 HEAD 的远端 CI、签名 runner 或生产部署证据。
- 当前 dirty 工作树执行 `cargo +1.100.1 test --workspace --release --locked --offline`：**251 项通过，0 失败，1 项既有 live-update 测试 ignored**；保存原始日志于 `/tmp/screenbridge-cargo-workspace-2026-12-14.log`（SHA-256 `2d1cc4ab9062a1321adc53966fb2c94699a8abbbeea25031130b74c88b36e584`）。此为本机 Rust/loopback 回归，不是 Windows 原生测试、移动 CI、真实兼容 endpoint、外网或设备验收。
- 当时的 [CI 与容器引用清单](ci-supply-chain-reference-inventory-2026-12-14-pre-gradle-action-removal.json) 记录 26 次 workflow action 使用、7 个仓库/ref；这是基本缓存模式下的历史中间快照。2026-12-14T13:38Z 移除 Gradle setup action 后的当前清单记录25次 action use、6个仓库/ref；当前报告的 `--verify-report` 已对生成器、workflow、Dockerfile、Compose 和解析后的引用复验通过，最终缓存行为及哈希见[action 移除证据](gradle-action-cache-action-removal-2026-12-14.md)。Dockerfile/Compose 的4个镜像仍固定到公开 Docker Registry manifest digest，采集时间和 digest 见[manifest digest 记录](container-manifest-digests-2026-12-14.md)。
- 许可证文件仍没有可自动确认的 SPDX 标识，记录为 `NOASSERTION`/`approved=false`；清单不涵盖 action 源码传递依赖、镜像层/OS 包、漏洞、签名 provenance 或法律批准。production 5.2 仍需非本实现作者审阅并填写发现、严重度和处置。
- 供应链引用已从可变 tag 改为不可变引用，但这不改变公网、真实设备、兼容 endpoint、正式签名、升级和独立安全审阅的状态；production 5.3 继续 `pending`，本快照不标记任何 OpenSpec 任务完成。

## 2026-12-14T12:05Z 当前验证复跑

- [本机验证记录](local-validation-2026-12-14-1205z.md)显示 `tools` 全量 **164 项通过**、`deploy/connectivity` **53 项通过**；`actionlint -ignore SC2046`、`inventory_ci_supply_chain.py --require-immutable --verify-report`、`openspec validate --all --strict`（10/10）、62 份 OpenSpec JSON 语法检查和 `git diff --check` 均通过。
- 本次复跑只验证当前 dirty worktree 的脚本、配置和文档边界；没有启动真实设备媒体、没有连接 RDP/RFB endpoint、没有部署公网或读取 operator secret。所有外部 endpoint、4K/高刷/AV1 真机、签名升级、生产恢复和独立审阅任务继续按矩阵保持 `pending`。

## 2026-12-14 RustSec 与回归跟进

- Cargo.lock 已做小范围安全更新：`serde_json 1.0.154 → 1.0.157`、`serde`/`serde_core`/`serde_derive 1.0.229 → 1.0.230`。当前 Cargo.lock SHA-256、cargo-audit工具哈希、RustSec database commit 和完整 advisory 汇总见 [RustSec audit 证据](rustsec-lockfile-audit-2026-12-14.md) / [JSON](rustsec-lockfile-audit-2026-12-14.json)。扫描仍有 1 条 RDP候选链 RSA Marvin advisory、10条 unmaintained 与9条 unsound 结果；无 yanked 包。RDP connector 目前未接入桌面客户端产品图且启用门关闭，但在上游依赖修复前不得宣称该候选完成安全验收。
- 此前 release workspace 在并行 harness 中偶发 direct ICE 集成超时；确认原因是同一 crate 的五个本地 ICE 集成测试并发竞争 UDP/mDNS 资源。现已加测试专用 `ICE_INTEGRATION_TEST_LOCK` 串行这些测试，不改变生产路径。最终 `cargo +1.100.1 test --workspace --release --locked --offline` 通过 **251 项、0失败、1项既有 live-update 测试 ignored**；完整 signaling/双channel集成与 RDP/移动/Rust 其他测试均通过，日志 SHA-256 `80d0b5044e76951c4dd1b6fe327d73a003e89f80057184835d8c595e6a2dd73d`。这仍是本机 Rust/loopback 回归，不是公网、真实设备、Windows 原生或发布签名证据。
- 最终 lockfile 下重新运行 `direct_path_probe wildcard` 通过：双方公布 literal-IP host candidates、均选 Direct、合成 DataChannel control echo 成功。完整 signaling 集成测试在测试锁修复后通过；该 probe 与集成回归仍只覆盖同机/loopback，不证明公网/NAT/UI/真实媒体路径。
- 其余门槛不变：真实设备媒体、4K/高刷、Windows原生/真实RDP、Apple RFB实际安全类型、iOS签名/ReplayKit、公网和生产恢复、release升级与独立审阅都保持 pending。该供应链与本地测试更新不完成生产5.2/5.3。
- 2026-12-14T12:12Z 对 RDP RSA advisory 做 crates.io 上游版本/约束复核：当前 connector release 精确 pin 仍阻止采用已经发布的稳定 RSA 修复链。没有对 RDP candidate 做 unsafe update、没有打开产品 gate；详细 API 快照见[依赖约束证据](rdp-rsa-upstream-constraints-2026-12-14.md)。该风险继续作为 5.2 独立审阅与 connector 上线阻断项。
- 2026-12-14T12:19Z 已对 RustSec 剩余10条 unmaintained/9条 unsound finding 全量执行反向依赖图检查：8个 package/version 至少有一条 all-target normal/build 路径抵达 UI/client 图，另外3个属于关闭的 RDP candidate 路径；按包报告与命令/输出哈希见 [RustSec path audit](rustsec-maintenance-soundness-paths-2026-12-14.md)。路径分析不等于产物 SBOM、运行时 reachability 或风险接受，全部告警保持原样待审。
- 2026-12-14T12:24Z 本机数据卷只读报告约19 GiB 可用、98%已用。本轮未清理缓存、删除产物或触发大型构建；保留所有已有工作树和证据。后续本地构建需先按项目自身资源门槛评估可用余量。
- 2026-12-14T12:34Z iOS Broadcast 正常 finish 已加入 pipeline host stop/终态快照的有界等待，55 项 VideoToolbox fixture、相关 Swift parse 通过；这是本地 lifecycle 实现证据，不是 ReplayKit system callback、iOS签名/分发、系统撤权、后台功耗或真机 viewer 收流。完整 Xcode build 未在本轮触发，mobile 3.1/3.2 仍 pending。
- 2026-12-14T12:54Z iOS prereq 复核确认 Apple Development identity 为0；两份现有 profile 均与 ScreenBridge App/Extension bundle 不匹配且缺 App Group entitlement。Xcode 有一台 iPhone 12 paired/available，但无匹配签名不能安装/运行 Broadcast Extension。只读摘要见[签名设备预检](../../mobile-controlled-host-assessment/ios-signing-device-preflight-2026-12-14.md)；不改变 mobile 3.1/3.2 pending 状态。
- 2026-12-14T13:06Z RustSec 数据库更新到当前 `main` commit 并重跑 lockfile 扫描：1 RSA漏洞、10 unmaintained、9 unsound、0 yanked；与旧snapshot相比未出现新 finding，RDP RSA advisory 仍 unresolved。复扫 hashes 与完整JSON见[RustSec当前DB报告](rustsec-current-db-followup-2026-12-14.md)。该结果不替代 frozen binary SBOM 或 independent review；production 5.2/5.3继续 pending。

- 2026-12-14T13:38Z Android workflow 已移除 `gradle/actions/setup-gradle`，改用固定 commit 的 `actions/setup-java` Gradle 缓存；inventory fixture 拒绝该 Gradle action 的缺省、enhanced、external 和 basic 配置，当前引用清单为25次 action use/6个唯一仓库。先前 basic-mode inventory 与许可证调查保留为历史快照；最终 workflow 和替代缓存源码 hash 见[action 移除证据](gradle-action-cache-action-removal-2026-12-14.md)。当前 active workflow 不再引用该 action，但不由此批准历史使用或其余供应链依赖；非作者审阅未完成，production 5.2/5.3 保持 pending。

## 2026-12-14T14:04Z 当前本机发布身份复核

- 源码身份检查36/36通过；现存Mac App/PKG、Android Debug/unsigned Release APK、iOS unsigned IPA均重新检查并按产物哈希记录。Mac App ad-hoc、PKG unsigned；Android Release APK缺签名；iOS IPA未签名且无provisioning profile；当前Windows候选EXE/setup缺失。详见[复核记录](current-local-release-identity-followup-2026-12-14.md)。
- release identity/mobile inspector/desktop inspector fixture 测试15/17/10项通过。检查未安装或启动设备、未运行升级、未运行ReplayKit或Windows原生安装；Release签名血缘、Windows实物、iOS provisioning与跨平台升级仍pending，production 4.2/4.3/5.1/5.3不勾选。

## 2026-12-14T14:20Z iOS设备签名准入跟进

- 本机有效代码签名 identity 为1个，Apple Development identity 为0；provisioning profile 目录有2个文件但本轮未读取其正文；此前获准的 `/Applications/ScreenBridge.app` bundle 不存在。没有签名、安装/启动 App 或触发 ReplayKit。
- 脱敏结果和边界见 [iOS签名前置复查](../../mobile-controlled-host-assessment/ios-signing-device-prereq-followup-2026-12-14-1420z.json)。iOS Development provisioning、真实广播、Viewer收流与功耗仍待验，production 4.2、5.1、5.3保持 pending。

## 2026-12-14T14:35Z 证书轮换验收状态

- production 3.3 已满足可复跑测试/预生产证书轮换任务：当前 `certificate_rotation.py` SHA-256 与真实服务演练 JSON 中的 runner hash 一致；old/new/rollback 的真实隔离 WSS 与 TURNS Allocate 六项检查通过。旧证书 warning、未来过期 fail-readiness 与具体证书错误路径也有记录。
- 当前回归 `test_preflight.py` 10/10、`test_certificate_rotation.py` 11/11通过。公网 ACME 自动续期和外部通知系统投递不是本次隔离演练覆盖范围；仍在生产部署/最终 release 的外部条件中保持 pending，3.3 的完成不提升公网或发布 readiness。

## 2026-12-14T14:41Z 本机 production preflight 复查

- 当前 `preflight.py` 输出 `ready=false`、scope=`static_configuration_only`；本机 operator env 和必填公网 DNS/WSS/TURN配置不可用，真实证书路径、公网 IPv4与shared secret未提供，Compose listener声明通过。机器报告与当前 preflight SHA 见[current preflight跟进](current-production-preflight-followup-2026-12-14-1441z.json)。
- 没有部署、没有读取或输出密钥/私钥、没有连接外部服务；公网DNS/WSS、TURN allocation、ICE/PAKE仍 `not_checked`。production 2.1/2.2/2.3、3.1、5.3继续 pending。

## 2026-12-14T15:26Z RDP 安全依赖兼容性跟进

- crates.io 新发布的 `ironrdp-connector 0.13.0` 声明使用 `picky rc.31`、`sspi 0.24` 和稳定 `rsa ^0.10`，理论上可跨过 `RUSTSEC-2023-0071` 修复阈值。对三个直接依赖执行的临时 release 编译失败：connector 源码引用 `ironrdp_pdu::rdp::rdstls` 与 `ironrdp_pdu::orders`，而声明解析的 `ironrdp-pdu 0.11.0` 不提供这些模块。
- 临时依赖修改已恢复，当前 RDP connector manifest 仍为 0.12.0，锁图仍解析至 `rsa 0.10.0-rc.18`；未 suppression advisory、未开放产品 gate。crate/API 响应 SHA、错误分类和恢复后的锁定版本见[0.13 兼容性记录](rdp-rsa-ironrdp-013-compatibility-2026-12-14.md)。RDP 真实 Windows endpoint、产品入口和签名发行包组成均未因此得到新验收。
- 上述两条是 2026-12-14 较早的历史观察，已由当日后续验证 supersede：当前 dirty worktree 使用与 connector 0.13.0 匹配的 `ironrdp-pdu 0.11.1`，Cargo.lock 解析到稳定 `rsa 0.10.0`。对该锁文件的 cargo-audit 0.23.0 记录为1099个依赖、0 vulnerability、10条 unmaintained、9条 unsound、无 suppression；RDP release 测试43/43、release check、Windows GNU `cargo check --tests` 和两份 partial source inventory 完整性复验通过。详细依赖与哈希见[IronRDP 0.13 更新验证](rdp-ironrdp-013-rsa-fix-validation-2026-12-14.md)及[机器摘要](rdp-ironrdp-013-rsa-fix-validation-2026-12-14.json)。本次复验验证的是本地候选锁图；Windows GNU 测试未在 Windows 执行，source inventory 不是发行二进制 SBOM。真实 Windows Pro/Server endpoint、原生 Windows/MSVC 打包、最终 release artifact composition 与独立安全审阅仍 pending，RDP 产品 gate 继续关闭。
- 这个本机源码/安全依赖观察不改变公网与设备行的状态；生产 preflight 仍 `ready=false`，真实公网、上一支持版升级和非作者安全审阅仍缺。production 5.2/5.3 保持 pending。

## 2026-12-14T16:03Z 本机验证复跑

- 当前 dirty 工作树上，tools 测试 **168/168**、connectivity 测试 **53/53** 通过；Compose `.env.example` 静态解析、OpenSpec strict 10/10 与 `git diff --check` 通过。细项及当前 HEAD 见[本机复验记录](local-validation-2026-12-14-1603z.md)。
- 2026-12-14T16:09Z 新的 production preflight 仍 `ready=false` / `static_configuration_only`；无操作员公网配置，DNS/WSS/TURN、有效证书、外部地址与 shared secret 未通过，真实外网检查均 `not_checked`。详细脱敏结果见[preflight follow-up](current-production-preflight-followup-2026-12-14-1603z.json)。
- 此次本机结果仍是主机单元/fixture/静态配置范围，不等于关联当前 HEAD 的 CI、生产部署、设备安装、屏幕采集、跨网 ICE/PAKE 或真实兼容 endpoint。未归档任务为58/85，生产5.1/5.2/5.3和所有外部验收继续 pending。
