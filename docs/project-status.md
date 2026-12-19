# ScreenBridge 立项目标与完整任务状态

状态快照：2026-12-15。任务以各 OpenSpec tasks.md 为准；本页集中展示立项目标和所有已规划任务，避免只查看当前实现 change 而遗漏早期目标。下方旧日期条目保留为当时观察，遇到后续 superseding 证据时以日期最新的说明为当前状态。

未归档计划共 **58/85 项完成**；加上已归档安全会话，共 **70/97 项完成**。这些比例只表示任务复选框数量，不表示产品完成百分比；构建通过、原型实现与真实设备验收分别记录。整体 goal 仍在进行中。

2026-12-14T12:05Z 当前验证跟进：新增[本机验证记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/local-validation-2026-12-14-1205z.md)，tools 全量回归 **164项通过**、connectivity **53项通过**，`actionlint -ignore SC2046`、不可变供应链报告 `--verify-report --require-immutable`、OpenSpec strict 10/10、62份 OpenSpec JSON 语法和 `git diff --check` 均通过。该回归仍不等于公网验收、真实设备媒体或正式发布。此前 direct ICE 测试互斥锁与 Cargo.lock/RustSec 结论不变：workspace 251项通过、1项既有测试 ignored，RDP 候选 RSA advisory 仍是上线安全门。当前 OpenSpec 任务计数保持57/85、目标 change 28项仍未完成。

2026-12-14T12:12Z 追踪 RDP 候选剩余 RustSec 风险：crates.io 已有 SSPI 0.24.0/Picky 7.0.0-rc.31/WinSCard 0.5.0 与稳定 `rsa 0.10.0` 的兼容约束，但 `ironrdp-connector 0.12.0` 仍精确 pin Picky rc26 和 SSPI 0.23 系列；`sspi 0.23.1` 本身也仍锁定受影响的 RSA rc18。只改 lockfile 无法安全消除风险，RDP gate 继续关闭；带 API 响应哈希的[依赖复核记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rdp-rsa-upstream-constraints-2026-12-14.md)给出上游发布/Fork 的解除条件。

2026-12-14T15:26Z 首轮对 IronRDP 0.13.0 的临时组合检查发现 Cargo 仍选择 PDU 0.11.0，导致 `rdstls`/`orders` API缺失。该初始失败被随后 PDU 0.11.1 核验与成功编译 supersede；历史复现记录仍保留于[初始兼容性证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rdp-rsa-ironrdp-013-compatibility-2026-12-14.md)。

2026-12-14T16:49Z 已在 ScreenBridge 当前工作树将 RDP candidate 更新到 IronRDP 0.13.0 配套依赖；RustSec 最新本机 DB 扫描1099个 lock packages为0 vulnerability、10条 unmaintained、9条 unsound、未 suppression。43项 release tests、release check、Windows GNU `cargo check --tests` 与 macOS/Windows GNU target source inventories 通过。RSA advisory 从当前 candidate lock graph 消除，但 Windows native/runtime、真实 Pro/Server endpoint 和独立审阅仍 pending，产品入口保持关闭。详细证据见[IronRDP 0.13 更新验证](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rdp-ironrdp-013-rsa-fix-validation-2026-12-14.md)。

2026-12-14T12:19Z 按 Cargo 反向依赖树复核 RustSec 中全部 10 条 unmaintained 和 9 条 unsound advisory：8 个 package/version 的 all-target normal/build 路径到达 UI/client 图，`atomic-polyfill`、`heapless`、`pin-utils` 3 个 package/version 属于关闭状态的 RDP candidate 路径。带 lockfile/database 输入哈希、逐项命令与树哈希的[归组报告](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rustsec-maintenance-soundness-paths-2026-12-14.md)已补入审阅材料；仍不代表二进制包含、运行时可达或风险接受，所有 finding 保持未抑制、待独立审阅 disposition。

2026-12-14T12:24Z 只读检查本机数据卷剩余空间约19 GiB（容量使用率98%）。本轮未清理缓存、删除产物或启动大型构建；现有 dirty worktree 与未跟踪证据均保留。空间读数只作为后续本机构建资源约束记录，不代替任一 OpenSpec 功能验收。

2026-12-14T12:34Z iOS ReplayKit 正常关闭路径新增有界等待：`broadcastFinished()` 等待 pipeline 最多5秒完成 host stop 与终态快照，等待 helper 上限10秒，超时不会无限阻塞。`tools/test-ios-broadcast.sh` 55项通过，新增队列阻塞 deadline 与完成断言；相关 Swift parse 和 `git diff --check` 通过。未运行系统 ReplayKit/签名构建，Mac 剩余空间约19 GiB；真实开始/停止、撤权、扩展强停、后台/功耗及 viewer 收流未验证，mobile 3.1/3.2保持 pending。详见[iOS广播生命周期复验](../openspec/changes/mobile-controlled-host-assessment/ios-broadcast-lifecycle-bridge-2026-12-14.md)。

2026-12-14T12:48Z 媒体 report 工具修正了请求/协商 codec 混淆、partial negotiation 假装完整、HEVC 4:4:4 后缀重复及 NaN/Infinity 数值接受问题；Mac self-test 现明确输出本次 codec 请求，缺失证据时报告 `unmeasured`。`tools` 全套167项、connectivity53项、SelfTest Swift parse、OpenSpec strict10/10和diff-check通过。未运行 Mac self-test、屏幕采集或 Xcode build；真实4K/高刷/AV1与热稳定数据仍缺，media 2.1–2.4/3.2保持 pending。详见[媒体测量工具复核](../openspec/changes/media-quality-validation/evidence/media-roadmap-2026-12-14.md)。

2026-12-14T12:54Z iOS签名/设备只读预检：本机 Apple Development identity 仍为0；两份未过期 profile 都不匹配 ScreenBridge App/Extension bundle IDs，也没有 App Group entitlement。Xcode发现一台 iPhone 12 paired/available、一台 unavailable；未安装或运行应用。实测门槛与脱敏字段见[iOS签名设备预检](../openspec/changes/mobile-controlled-host-assessment/ios-signing-device-preflight-2026-12-14.md)，ReplayKit 3.1/3.2继续 pending。

2026-12-14T13:06Z RustSec advisory DB 已更新到当天最新可见的 main commit `2aa72f01d9f4cb3f1a61fc63604a78a6c08caee1` 并复扫 Cargo.lock：计数仍为1条 RDP-only RSA vulnerability、10条 unmaintained、9条 unsound、0 yanked；没有 suppression 或 lockfile 改动。详情及 JSON hash 见[RustSec当前DB复扫](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rustsec-current-db-followup-2026-12-14.md)。

2026-12-14T13:38Z Android workflow 已完全移除 `gradle/actions/setup-gradle`，由固定 commit 的 `actions/setup-java` 提供 `cache: gradle` 缓存；供应链 inventory 拒绝任何 `gradle/actions/setup-gradle` workflow 引用。更新后的 inventory 为25次固定 action 引用、6个唯一 action 仓库/ref，4个容器镜像仍固定 digest；此前 `cache-provider: basic` 与上游许可证范围报告保留为历史记录。最终 workflow、替代缓存源码和清单哈希见[action 移除证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/gradle-action-cache-action-removal-2026-12-14.md)。这减少了当前 CI 的许可依赖，但不批准历史使用或其余依赖，非作者安全/许可审阅仍 pending。

2026-12-14T13:50Z Android 设备只读复核：ADB 当前列出6个已连接设备条目；HUAWEI BKL-AL20/API29 的 Agent Activity 仍在前台，MediaProjection 无活动投影。没有读取设备 serial/version/hash，没有安装、启动、停止、点按或请求录屏，也没有采集画面；当前前台会话保持原状。详见[设备只读跟进](../openspec/changes/mobile-controlled-host-assessment/android-device-readonly-current-followup-2026-12-14.json)，该记录不计媒体或实机连接验收。

2026-12-14T14:04Z 本机跨平台身份复核：source audit 36项通过；Mac App/PKG元数据匹配但分别 ad-hoc/unsigned，Android Debug包只验证到Debug signer、Release包实际 unsigned，iOS IPA unsigned且无profile；当前 Windows EXE/setup 候选缺失。15/17/10项 source/mobile/desktop身份测试通过，完整SHA和边界见[身份复核记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/current-local-release-identity-followup-2026-12-14.md)。没有安装或启动设备，升级、Windows原生包、iOS provisioning和release signing继续 pending。

2026-12-14T14:06Z 对预登记的 Apple RFB 与 Windows RDP endpoint 各做一次无凭据复查，均为 TCP timeout；RFB 探针未收到 banner，也未发送版本，RDP 未进行协议协商。没有认证或启动桌面会话。脱敏阶段结果见[端点状态跟进](../openspec/changes/compatibility-protocol-connectors/endpoint-reachability-readonly-followup-2026-12-14-1406z.json)；兼容 connector 真机验收仍 pending。

2026-12-14T12:15Z HUAWEI BKL-AL20 只读身份复查确认仍安装 Agent SHA `baa87a60…ae719`，而本机新 Debug Agent SHA 为 `4e20f2a2…9aec9`；MediaProjection=null，Agent 主界面仍在前台。没有覆盖或打断运行会话，也没有请求录屏权限；该检查只确认新构建尚未在设备安装，不是媒体或升级验收。详见[设备状态快照](../openspec/changes/mobile-controlled-host-assessment/android-device-readonly-status-2026-12-14-latest.md)。

2026-12-14T11:08Z 当前安全/回归跟进：Cargo.lock 仅依赖版本更新 `serde_json 1.0.157`、Serde 家族 `1.0.230`，RustSec 扫描将初始4条 vulnerability advisory 降为1条，并清除已 yanked 的 `1.0.229`。剩余 `RUSTSEC-2023-0071` 仅在未接入产品的独立 RDP connector/SSPI→Picky prerelease 链；精确依赖约束阻止单独升级 RSA，RDP 上线前仍是安全门。另有10条 unmaintained、9条 unsound advisory 未抑制。证据见[RustSec 锁文件审计](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rustsec-lockfile-audit-2026-12-14.md)。先前 direct ICE 集成测试的间歇超时由测试 harness 并行竞争本机 UDP/mDNS 资源造成，现已通过测试专用互斥锁修复；最终 workspace 251项通过、1项既有测试 ignored。该回归仍不等于公网验收或真实设备媒体，tools 163项、connectivity 53项、OpenSpec strict 10项及 `git diff --check` 通过。当前 OpenSpec 任务计数保持57/85、目标 change 28项仍未完成。

2026-12-13T23:06:10Z 的当前状态复核没有更改任务勾选：目标 OpenSpec 变更仍有29项未完成。HUAWEI BKL-AL20/API29 当前安装 Agent 哈希与本地 Debug APK 相同，MediaProjection 为 null；这是只读身份状态，不是新媒体观测，180.802秒历史结果仍绑定旧 APK。生产静态预检仍为 `ready=false`，本地工具136项、connectivity 53项、OpenSpec strict 10项通过。详见[最新设备状态](../openspec/changes/mobile-controlled-host-assessment/android-device-readonly-status-2026-12-14-post-refresh.json)、[公网预检](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/current-production-preflight-2026-12-14.json)和[发布准备度记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/release-readiness-2026-12-13.md)。

2026-12-14T00:26Z Android runtime license inventory 更新为85/85组件有可解析的许可证元数据，pending为0。`listenablefuture:1.0`从其parent `guava-parent:26.0-android`继承Apache-2.0声明，子/父POM哈希与Maven Central allowlisted HTTPS读取匹配；见[许可证继承记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-listenablefuture-license-inheritance-2026-12-14.json)。本轮工具套件150项、connectivity53项、OpenSpec strict10项通过。这不是法律批准或binary provenance，独立安全审阅仍未完成。

2026-12-14T00:49Z 无凭据复核受控Mac Screen Sharing TCP 5900 与Windows RDP TCP 3389 均超时；没有进行RFB/RDP协商或登录。Rex Windows host SSH认证失败、server-node缺少Rex，见[兼容endpoint快照](../openspec/changes/compatibility-protocol-connectors/endpoint-reachability-check-2026-12-14.json)。这只确认当前网络不可达，不推断主机或防火墙原因；connector真实验收仍pending。

2026-12-14T02:25Z 对同一已登记Mac/Windows endpoint 再做无凭据复核：RFB探针未收到banner、Windows RDP TCP仍超时，未进行协议登录或启动桌面会话；报告见[endpoint复查](../openspec/changes/compatibility-protocol-connectors/endpoint-reachability-followup-2026-12-14.json)。真实兼容connector验收仍pending。

2026-12-14T01:07Z 新增并运行单目标RFB安全类型探针；Mac目标连接超时，未收到banner、未发送版本或安全类型，未提供凭据。探针仅用于之后endpoint恢复可达时可复跑，不替代真实会话验收。报告见[本次RFB探针](../openspec/changes/compatibility-protocol-connectors/apple-rfb-probe-2026-12-14.json)；本轮全套tools测试156项、connectivity53项、OpenSpec strict10项通过。

2026-12-14 本机复跑 RDP 安全策略测试40项全部通过后，兼容协议 change 的本地安全策略任务3.2已完成；全局 OpenSpec 任务计数为57/85，目标 change 尚有28项未完成。RDP 产品入口仍关闭，真实 Windows endpoint 登录、产品证书确认 UI、首帧与输入互通仍待1.1/3.1，Windows/Apple endpoint 和生产公网验收不因该本地策略测试而放行。

2026-12-14T01:39Z 对本地 `dist/ScreenBridge.app` 尝试 Mac self-test 后由 Screen Recording preflight 返回 skipped/exit 2；没有启动媒体 host、捕获屏幕或读取旧 telemetry。脱敏报告 [mac-selftest-2026-12-14-dist-bundle.json](../openspec/changes/media-quality-validation/samples/mac-selftest-2026-12-14-dist-bundle.json) 已通过 schema parser，全部媒体字段为 `unmeasured`；既有用户 self-test 日志与 telemetry 已逐字节恢复。DELL U2520DR 面板像素为3840×2160，活动 UI 模式1920×1080@60Hz；这不是 ScreenBridge 4K 会话证据，详见[媒体路线图复核](../openspec/changes/media-quality-validation/evidence/media-roadmap-2026-12-14.md)。

当前分层发布状态见 [2026-12-14 release-readiness 快照](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/release-readiness-2026-12-14.md)：CI、产物、真机、兼容 endpoint、公网、升级、恢复与独立审阅分别记录 partial/pending；整体不具备发布条件，production 5.3 保持未完成。

2026-12-14 本机 macOS App/PKG、Android controller/agent Debug APK 与 iOS unsigned IPA 已用当前工件只读检查器重新核验，见[桌面身份报告](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/current-macos-artifact-identity-2026-12-14.json)和[移动身份报告](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/current-mobile-artifact-identity-2026-12-14.json)。元数据匹配不等于正式签名或升级：Mac App ad-hoc、PKG unsigned、Android为Debug signer、iOS未签名；本机没有有效 ScreenBridge Windows 当前包。production 4.2 继续 pending。

后续 2026-12-14T06:58Z 又以 dirty worktree 重建 Android Controller/Agent Debug APK，当前本地哈希为`423e821531644dfc029bcf0ace7afd34c2537dc9469eb53fa1a765fbfc669fb4`和`4e20f2a21da694d692200227260c96639617805b351b8051c5789c42a189aec9`；identity检查显示 metadata匹配源码、签名仅为Debug。iOS本轮仅作 unsigned Simulator App+Extension build，没有生成新IPA。新证据见[移动平台构建记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/mobile-platform-builds-2026-12-14.md)；没有重装或读取设备当前Android APK状态，也没有设备媒体/ReplayKit观测。

随后 Android Controller/Agent Release变体构建成功，但缺既有release keystore；两个unsigned APK经identity检查都报告 `apk_signature_missing`，签名包装器在写入 `dist` 前阻断。APK包内16KiB native检查、native哈希映射和DEX名称归属记录见[unsigned Release结构化证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-unsigned-release-build-2026-12-14.json)，不构成可安装发布/升级证据。当前来源重建的iOS device/simulator FFI及XCFramework哈希与未签名Simulator build见[同一移动平台记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/mobile-platform-builds-2026-12-14.md)；未生成IPA或启动ReplayKit。

2026-12-14T02:35Z 本机 direct ICE 复测见[局部 direct 复验](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/local-direct-path-recheck-2026-12-14.json)及[追加稳定性记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/local-direct-signaling-stability-followup-2026-12-14.json)：更新后的 wildcard 对照7/7、同机 signaling/PAKE/direct 集成测试累计7/7、非loopback自 UDP 收取1/1成功；曾有一次 wildcard `finish_offer` 失败，之后7次未重现，根因未知。这是同机路径证据，不是公网验收；production 2.3保持 pending。

2026-12-14 Android Agent 状态语义复核修正了首帧前过早显示 `Streaming`：现在首个有效 H.264 access unit 交给 v3 host adapter 后才进入 streaming，无首帧15秒则 fail-closed 停止；hostAccepted 与是否有 viewer 单独呈现。Android host 状态为进程内 StateFlow，不是磁盘快照。随后将设置页 FPS/码率明确为会话累计平均并说明 host send call 成功不证明远端显示；当前双 flavor 各55项单测、mobile-ffi 17项测试和 Android Debug build 通过，证据见[首帧状态门复核](../openspec/changes/mobile-controlled-host-assessment/android-agent-first-frame-validation-2026-12-14.md)与[指标语义复核](../openspec/changes/mobile-controlled-host-assessment/android-agent-metrics-semantics-2026-12-14.md)。没有设备操作或新媒体采集，OpenSpec mobile-host 2.2仍pending。

2026-12-14 本轮继续核验当前 dirty worktree：`cargo +1.100.1 test --workspace --release --locked --offline` 为251项通过、1项既有 live-update 测试 ignored；包含 RDP PoC 新 stdin 边界测试。Windows GNU Zig/LLVM 的 RDP connector 与完整 client `cargo check --tests` 通过，但 Windows 测试未在 Windows 执行。RDP 共享viewer错误保留回归和 native AppKit 失败状态/无额外功能控件 fixture 通过，native viewer 总计74 checks；媒体 report/benchmark/4K codec 工具30项、连接部署/恢复工具53项均通过。macOS 4K/高刷 self-test 仍因获准 bundle 缺失而跳过，生产 preflight 当前 `ready=false`，缺真实DNS、证书、TURN外网配置与密钥。没有启动 MediaProjection/ReplayKit、兼容endpoint登录、公网部署或真实设备媒体会话；全局任务仍57/85，5个活跃change为28/56项完成。

2026-12-14T08:20Z 当前工具回归复跑：`tools` 全套157项通过，`deploy/connectivity` 53项通过；涵盖 unsigned Release APK 签名缺失分类、APK/DEX/native inventory、artifact/release identity、媒体工具和 preflight/connectivity边界。工具回归不改变真实设备、公网、签名、兼容 endpoint 或独立安全审阅的 pending 状态。

2026-12-14T04:39Z 当前本地 HEAD `abc37f2` 没有对应 GitHub Actions run；分支最近 workflow 记录来自更旧 SHA。Rex Windows runner 当前 SSH 公钥认证失败，server-node 无可用 Rex。具体复核见[生产验收任务5.1](../openspec/changes/production-deployment-and-delivery-acceptance/tasks.md)；没有触发远端 workflow。

2026-12-14 本机 signing 库存复查为1个 Developer ID Application、0个 Apple Development/Apple Distribution identity，provisioning profiles目录有2个文件但未核验为目标 App/Extension 的匹配 profile。临时目录签名验证在 `codesign` 阶段无输出超过3分钟后中断，临时目录清理，`dist` 未触碰；随后桌面产物检查仍确认 App ad-hoc、PKG unsigned 且 bundle/version/hash有效。未安装或启动产物，发布签名与升级验收保持 pending。

2026-12-14T00:08Z 又增加 Android DEX 类名依赖归属检查：当前四个 Debug/unsigned Release APK 的每个报告均绑定APK/DEX SHA；12,032个类名可唯一匹配到锁定缓存中的63个Gradle组件，另有Controller 200、Agent 203个匹配到本地编译输出并记录classfile哈希及`SourceFile` basename，其余类仍未归属。完整[报告和限制](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-dex-class-attribution-2026-12-14.md)；本机全套tools测试147项、connectivity测试53项、OpenSpec strict 10项通过。它不证明DEX字节码/源码等价、Release签名或完整SBOM，production 5.2仍待独立安全审阅。

## 立项目标与交付门槛

| 目标 | 当前已交付的实现 | 尚需完成的目标 |
|---|---|---|
| 安全的跨平台互联互控 | Windows/macOS 桌面实现，Android/iOS 控制端，v3 PAKE 与加密 LAN 会话 | 跨端真实设备矩阵、安装升级和最终发布验收 |
| 自托管跨网络连接 | 信令、一次性邀请、ICE/TURN、路径状态、本地服务恢复及隔离测试部署的 TURN 密钥轮换 | 真实公网服务部署、双网络 direct/relay、生产恢复与证书续期/告警 |
| 移动设备作为被控端 | Android 独立 Agent 视频原型与权限隔离、三分钟真机到 Mac 收流及显示层观测，iOS 最小广播视频 adapter 与整合构建 | Android 物理呈现/端到端测量，iOS 真机广播生命周期；系统不支持的输入保持 unsupported |
| 手机触控板操作远端 Mac | [两端手势设置与识别、加密回环和 Mac 事件验证](mobile-mac-trackpad.md) | iOS 和 Android 真机到 Mac 的应用响应、系统拦截与手感验收 |
| 兼容已有远程桌面协议 | 共享协议/目标/capability 模型、禁用入口、RDP 安全 PoC、adapter 和独立 viewer 窗口候选 | 真实 Windows/Apple endpoint 安全验收、产品工厂接线、凭据/画面/输入互通与端到端桌面 viewer 集成 |
| 清晰、低延迟的媒体与可发布产品 | H.264/HEVC、测量 schema/工具、AV1 支持研究、ProRes no-go、发布清单检查 | 4K/高刷、30 分钟持续测试、AV1 同条件实测、真实签名包升级与独立安全审阅 |

## 所有计划的任务数量

RDP 已修复目标专属证书绑定、取消/超时、明文用户名 cookie 与隐式 TLS 密钥日志问题；RDP connector 最新43项、core 123项、desktop client 29项及 UI 20项本地测试通过，UI另有1项既有 live-update 测试忽略。当前 Mac host SwiftPM product build 通过，connector viewer synthetic AppKit fixture 74 checks 通过，范围不含真实endpoint帧/input或物理呈现。RDP PoC 密码改为有界重定向 stdin 并拒绝旧密码环境变量。完整 `screenbridge` client、共享 UI 和 RDP connector 已有 Windows GNU target 交叉检查记录；共享 adapter、有界 session pump 和独立 Windows GDI/macOS AppKit viewer 窗口候选尚未通过产品工厂接入，产品验收门仍关闭，且没有真实 Windows endpoint 互通证据。MSVC target 仍缺 SDK/C headers；Windows GNU target check 也不等于 Windows package/runtime。Apple 仍只有无凭据系统 viewer 交接计划，入口关闭。iOS 暂停恢复竞态修复通过42项合成检查及重建；这些局部实现与构建不替代真实endpoint、签名设备或公网门槛。

证书旧→新→回滚已取得真实Caddy/coturn/signaling隔离栈6项通过证据，见 [证书轮换结果](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-certificate-rotation-2026-12-13.json)。公网、ACME及外部告警仍未验证，production3.3与总任务计数保持不变。

媒体路线图文档验收现已完成；[2026-12-13快照](../openspec/changes/media-quality-validation/evidence/media-roadmap-2026-12-13.md)汇总Android部分真实LAN结果、本轮本机构建/回归、M2 4K@60离屏硬编吞吐与桌面真实4K/高刷新、AV1和ProRes缺项。离屏结果不满足真实桌面host/viewer验收门槛。

共享状态文案已修复，controller/agent各52项测试与双APK通过；新Agent已在BKL覆盖安装并取得46帧原生短测及App按钮停止证据，见 [更新包复测](../openspec/changes/mobile-controlled-host-assessment/android-ui-recheck-2026-12-13.md)。另已完成 [M2离屏codec局部研究](../openspec/changes/media-quality-validation/evidence/m2-codec-offline-2026-12-13.md)和[4K@60离屏H.264/HEVC检查](../openspec/changes/media-quality-validation/evidence/m2-codec-offline-4k60-2026-12-13.md)，均不替代目标设备同条件会话验收。

本轮 Android 实测为已安装 Debug Agent 的 warm LAN 会话，180.249 秒内原生 Viewer 收到并提交显示层 665 帧、解码失败 0。物理呈现、完整端到端延迟与功耗仍未测，任务计数不变；实际包哈希和资源释放见 [设备观测](../openspec/changes/mobile-controlled-host-assessment/android-native-observation-2026-12-13.md)。当前Agent fbc01c12与当前Mac viewer cc53bafc另完成180.714秒/661帧独立复测，decode0且资源清理确认，见 [当前产物真实收流](../openspec/changes/mobile-controlled-host-assessment/android-current-native-observation-2026-12-13.md)。最新本地构建、移动包身份、TURN 轮换和依赖 inventory 见 [12-13 发布准备度快照](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/release-readiness-2026-12-13.md)。

| 计划 | 已完成 | 总数 | 尚余 |
|---|---:|---:|---:|
| [立项基础与跨平台骨架](../openspec/changes/bootstrap-screenbridge-foundation/tasks.md) | 8 | 8 | 0 |
| [局域网安全会话（已归档）](../openspec/changes/archive/2026-12-10-secure-lan-session-transport/tasks.md) | 12 | 12 | 0 |
| [自托管信令与公网连接实现](../openspec/changes/self-hosted-internet-connectivity/tasks.md) | 7 | 7 | 0 |
| [连接模式与路径状态](../openspec/changes/connection-mode-status/tasks.md) | 7 | 7 | 0 |
| [品牌、包与内部命名](../openspec/changes/screenbridge-internal-rebrand/tasks.md) | 7 | 7 | 0 |
| [移动设备作为被控端](../openspec/changes/mobile-controlled-host-assessment/tasks.md) | 5 | 9 | 4 |
| [移动端 Mac 触控板手势](../openspec/changes/mobile-mac-trackpad/tasks.md) | 5 | 6 | 1 |
| [Windows RDP 与 Apple 兼容协议](../openspec/changes/compatibility-protocol-connectors/tasks.md) | 7 | 15 | 8 |
| [4K、高刷新率与编码评估](../openspec/changes/media-quality-validation/tasks.md) | 6 | 11 | 5 |
| [生产部署与最终交付](../openspec/changes/production-deployment-and-delivery-acceptance/tasks.md) | 6 | 15 | 9 |

## 全部任务

以下保留原任务的编号、描述和完成状态。每个计划的链接包含详细测试证据和未完成原因；未勾选项仍属于整体 goal，不以环境暂缺为由删除。

### 立项基础与跨平台骨架

来源：[bootstrap-screenbridge-foundation](../openspec/changes/bootstrap-screenbridge-foundation/tasks.md)。

- [x] 1.1 新增上游来源说明，记录 uulan `90c7dda`、MIT 许可和保留第三方许可义务；核对文件与上游 LICENSE/提交信息一致。
- [x] 1.2 编写 ScreenBridge 项目 README，说明四种桌面组合、移动控制端、构建前置条件、当前明文局域网限制和未实现能力；用仓库代码与协议文档逐项核实描述。
- [x] 1.3 将桌面和移动安装包的用户可见名称、显示名及项目身份改为 ScreenBridge；检查 Info.plist、Android/iOS 清单和 UI 不再向用户显示 uulan 产品名，同时不重命名内部 FFI 符号。
- [x] 2.1 在“允许被控”页面和连接状态旁加入醒目的未加密提示，写清只限可信局域网、禁止端口映射公网；检查桌面被控页、iOS/Android 关于页的提示覆盖。
- [x] 2.2 保持现有 H.264/HEVC 协商和移动控制端行为；确认 HEVC 不可用时桌面编码器回退 H.264、Android 会清除不兼容 HEVC 设置，iOS/Android 仍仅作为控制端。
- [x] 2.3 运行 Rust 核心与 UI 测试：`cargo test -p uulan-core` 79 项通过，`cargo test -p uulan-ui` 11 项通过、1 项上游网络测试 ignored。macOS/iOS 自测因缺完整 Xcode（仅有 Command Line Tools）未能启动；Android 单测因缺 Build Tools 36.0.0 且代理访问 Google SDK 返回 405 未能启动。
- [x] 2.4 运行 `openspec validate bootstrap-screenbridge-foundation --strict`，修正规格、场景或结构问题，确保 change 可以独立验收。
- [x] 3.1 检查本 change 的 Git diff 只包含基线导入、产品身份、明文告知和对应 OpenSpec 工件，再创建一个描述清楚的独立 Git commit。

### 局域网安全会话（已归档）

来源：[archive/2026-12-10-secure-lan-session-transport](../openspec/changes/archive/2026-12-10-secure-lan-session-transport/tasks.md)。

- [x] 1.1 在共享 Rust core 中加入 RFC 9382 SPAKE2-P256 的 client/host 握手状态、双向确认和 HKDF 分方向密钥派生；用双方角色互通、错密码和不同用途上下文测试验证。
- [x] 1.2 实现 TCP 加密记录与 UDP XChaCha20-Poly1305 包封装、严格 TCP 序列和 4096 包 UDP 重放窗口；用单元测试验证跨方向/跨会话密钥隔离、篡改拒绝、乱序接受、重复/过期包拒绝及计数器边界。
- [x] 2.1 将共享 Rust 控制端改为先 PAKE 再发送 v3 加密 Hello，并用安全流处理后续控制 TCP 和会话 UDP；通过回环 host 测试及旧版拒绝测试验证不发送密码、不出现明文回退。
- [x] 2.2 将 Windows 被控端的认证、TCP 控制/文件及 UDP 视频/音频/输入切换到共享安全原语；运行 Windows host 的协议单测并交叉验证所有包类型和错误密码拒绝。
- [x] 3.1 增加受限 C FFI 安全会话接口，并使 Swift macOS host 在 TCP 入口进行同协议 PAKE、对控制记录加解密；通过完整 Xcode 构建和 FFI 握手测试验证 Swift/Rust 的确认 MAC 与记录格式一致。
- [x] 3.2 对 Swift `UdpServer` 的视频、音频、键鼠、NACK、ping、遥测和 heartbeat 加密/验证；运行 Mac/Windows 共享 UDP 测试及 macOS 自测确认丢包恢复和帧率通路保持。
- [x] 3.3 让 Windows、Mac、iOS、Android 发起的独立文件连接也经过新的 PAKE 与加密记录；运行双向文件、剪贴板虚拟文件和错误会话 token 测试。
- [x] 4.1 用操作系统 CSPRNG 生成 16 字节随机主机密码并以 32 位十六进制显示；测试输出长度、字符集和已有自定义密码校验不变。
- [x] 4.2 在 Windows Rust host 与 macOS Swift host 实现按源 IP、有界状态、上限 8 秒的认证失败指数退避；测试失败退避、过期清理、表容量限制与成功清零，确保不干扰现有会话。
- [x] 4.3 更新协议文档和 UI 错误提示，说明 v3 必须双端升级、失败不降级，以及发现广播仍暴露设备名/IP；通过文档/界面字符串检查确认不再声称 v2 明文仍可安全连接。
- [x] 5.1 增加协议级端到端测试，覆盖 Windows↔Windows、Windows↔Mac、Mac↔Windows、Mac↔Mac 的安全握手、视频/音频/键鼠、剪贴板/文件、密码错误、重放、篡改和旧协议拒绝；运行可用的跨平台 CI。
- [x] 5.2 检查 Git diff 仅包含本 change 的安全协议实现、测试、文档和 OpenSpec 工件，再为本 change 单独创建一个 Git commit。

### 自托管信令与公网连接实现

来源：[self-hosted-internet-connectivity](../openspec/changes/self-hosted-internet-connectivity/tasks.md)。

- [x] 1.1 新增 Rust WebRTC ICE 传输模块，使用可靠控制 DataChannel 和无序/不重传媒体 DataChannel；运行本机双端测试，验证 SDP/candidate 交换和数据传输不依赖公网服务。
- [x] 1.2 将现有 v3 PAKE 控制流和认证 UDP 包接入 DataChannel adapter；测试回环主机/控制端会话、错误密码拒绝和丢包恢复，并确认原局域网 socket 路径保持可用。
- [x] 2.1 实现 WSS rendezvous 服务，用高熵、单次使用且过期的邀请码配对；只转发 SDP/ICE 协商与短期 TURN 凭证，并测试配对、过期、重用拒绝和房间数量限制。
- [x] 2.2 提供可自托管 TURN 部署和短期凭证；关闭直连候选运行双端测试，验证 ICE 回退到 TURN 且中继载荷仍为 DTLS 加密 DataChannel 数据。
- [x] 3.1 将 Rust 传输接入 Windows/macOS 桌面端与 iOS/Android 控制端；macOS Swift 媒体主机通过本机 socket adapter 保持兼容，并在各平台验证会话启动、结束和重连。
- [x] 3.2 加入彼此独立的网络路径选项：自动、优先直连、优先中继、仅局域网；实时状态显示实际 ICE/TURN 路径，并验证协议兼容模式不会被网络选项隐式切换。
- [x] 4.1 运行 Windows、macOS、iOS、Android 与自托管服务 CI/集成测试；验证局域网 v3、ICE 直连、TURN 回退、邀请码过期、错误密码拒绝以及不会降级到明文协议。

### 连接模式与路径状态

来源：[connection-mode-status](../openspec/changes/connection-mode-status/tasks.md)。

- [x] 1.1 在桌面设备页区分扫描中、扫描完成有结果和扫描完成无结果，并验证无结果时不再显示加载文案；用 UI 状态测试覆盖三种情形。
- [x] 1.2 在发现设备、最近设备和手动 IP 目标上展示一致的 IP 直连语义；发现结果继续显示已知有线/Wi-Fi 路径，手动地址不猜测网段；运行 `cargo test -p screenbridge-ui` 并检查 UI preview。
- [x] 1.3 统一桌面状态栏、连接表单和被控页中的连接中、已连接、重连中、已断开/失败、等待被控和正在被控标签；测试连接是否完成时的状态映射及失败原因保留。
- [x] 2.1 在 iOS 设备列表和连接表单显示 IP 直连及扫描/空结果/最近设备无响应状态；运行 iOS 构建并检查对应 UI 状态测试。
- [x] 2.2 在 Android 设备列表和连接表单显示 IP 直连及扫描/空结果/最近设备无响应状态；运行 Android 单元测试和 debug 构建。
- [x] 2.3 在 iOS 与 Android 会话界面用一致文案映射连接中、已连接、重连中、断开和失败，并保留平台原有的错误详情、取消和重试入口；运行移动端测试并核对状态转换。
- [x] 3.1 对照 connection-status 的每个场景检查 Windows、macOS、iOS、Android；运行桌面、iOS、Android 可用 CI，确认用户界面只声明当前已实现的 IP 直连能力。

### 品牌、包与内部命名

来源：[screenbridge-internal-rebrand](../openspec/changes/screenbridge-internal-rebrand/tasks.md)。

- [x] 1.1 将 Rust workspace crate/bin、Swift package/product/module、C FFI headers/symbols 和 JNI 绑定统一为 ScreenBridge 名称；运行 core、UI、mobile-FFI 测试与 Swift 语法检查。
- [x] 1.2 将 Android Kotlin namespace、源文件包路径、Manifest 与测试迁移到 ScreenBridge；运行 Android 单元测试和 debug APK 构建。
- [x] 2.1 保持 iOS bundle identifier、Android applicationId/签名和 macOS bundle identifier 不变；验证升级元数据及现有 Android 签名证书。
- [x] 2.2 迁移 Rust/macOS/iOS/Android 配置、偏好、日志和临时文件路径，并保留旧路径读取/清理逻辑；运行迁移测试，覆盖新旧目录同时存在时不覆盖新数据。
- [x] 2.3 将 Windows 服务、缓存、安装目录和防火墙规则改为 ScreenBridge，并兼容停止/迁移既有 uulan 服务；运行 Windows workspace tests 和安装包构建。
- [x] 3.1 更新签名变量、FFI framework、安装器、self-test 与 CI 产物路径；本地检查 shell/YAML/Plist 和 UI preview。
- [x] 3.2 运行 Windows、macOS、iOS、Android CI，核对安装升级身份与 ScreenBridge UI 预览，并确认会话线协议没有因改名而变化。

### 移动设备作为被控端

来源：[mobile-controlled-host-assessment](../openspec/changes/mobile-controlled-host-assessment/tasks.md)。

- [x] 1.1 在共享模型中定义 `screen_capture`、`remote_input`、`audio_capture`、`background_session`、授权状态和限制原因，并为 Android/iOS 提供默认探针；通过 Rust/Swift/Kotlin 单元测试验证序列化、未知状态回退和现有控制端不受影响。
- [x] 1.2 在 Android 和 iOS 的“允许被控”入口展示探针结果、授权动作、停止会话方式和平台限制；运行 Swift parse、Android 编译/单测和 UI 状态快照检查。
- [x] 2.1 增加仅在用户明确授权后启动的 MediaProjection + 前台服务实验 host；验证授权撤销、服务停止、应用切后台和屏幕旋转都能产生明确 host 状态并释放资源。
- [ ] 2.2 将 Android 实验视频帧适配到现有 v3 视频 host adapter 的最小接口，限制原型分辨率/帧率并记录 CPU、内存、电量和端到端延迟；运行真机或模拟器实验记录和视频协议回环测试。当前原型的 `audio_capture` SHALL 保持 unsupported，不请求录音权限，也不声称 v3 host 支持音频发送。
- [x] 2.3 将 Android `remote_touch` 与 `remote_keyboard` 分开探测；当前构建未集成 AccessibilityService 时触控保持 `unsupported`，普通非 root 通用硬件键盘保持 unsupported；覆盖无权限/用户撤销场景的 Android 单测和权限文档。
- [ ] 3.1 建立 ReplayKit Broadcast Upload Extension 骨架和主 App 授权/停止状态桥接；验证用户开始/停止广播、扩展异常退出和系统撤销授权都能回传状态。
- [ ] 3.2 验证样本缓冲到现有视频/音频 host adapter 的最小传递路径，记录系统录屏提示、后台行为、功耗和可分发性；运行 Xcode build、Extension 单测或设备实验记录。
- [x] 3.3 将 iOS 远程输入声明固定为系统实际支持的状态，并在 UI/文档中区分“屏幕共享”和“完整远控”；运行 Swift parse、UI 状态检查和 App Store 限制文档审阅。
- [ ] 4.1 汇总 Android/iOS 版本与设备矩阵、权限/生命周期状态图、限制和后续建议；运行 Android/iOS/桌面 CI，确认现有移动控制端、LAN v3 和公网连接测试不回归。

### 手机触控板操作远端 Mac

来源：[mobile-mac-trackpad](../openspec/changes/mobile-mac-trackpad/tasks.md)。这是手机作为控制端时的手势输入能力，与 Android/iOS 作为被控端的屏幕采集任务分开跟踪。

- [x] 1.1 定义可选能力、加密控制消息、Mac 端输入与事件验证。
- [x] 1.2 实现共享识别器、桥接与多指序列测试。
- [x] 2.1 接入 Android 会话设置、触摸与取消路径，测试并构建。
- [x] 2.2 接入 iOS 会话设置、触摸与取消路径，构建验证。
- [x] 2.3 交付调研报告、手势表与分层验证记录。
- [ ] 2.4 验收 iOS 和 Android 真机至 Mac 的应用响应、系统拦截与手感。

### Windows RDP 与 Apple 兼容协议

来源：[compatibility-protocol-connectors](../openspec/changes/compatibility-protocol-connectors/tasks.md)。

- [ ] 1.1 在受控 Windows Pro/Server endpoint 上以 IronRDP 0.12/0.13 low-level connector/session PoC 完成 CredSSP/NLA、TLS 和证书验证 callback、桌面图像输出及键鼠输入；确认禁用 TLS-only/legacy 安全协商；覆盖错误凭据、未信任证书和断线，并记录 MSRV、feature/license 清单与构建依赖。
- [ ] 1.2 在受控 macOS Screen Sharing endpoint 上探测实际通告的 RFB/Apple 安全类型，分别验证 Apple ARD、Apple 原生 `vnc://` 客户端和 VNC compatibility-password 配置；抓包确认认证后 framebuffer/keyboard 是否加密，禁止记录真实凭据，产出安全类型/系统版本/客户端矩阵。
- [x] 1.3 依据两个 PoC 写出 connector 选择记录：RDP 内嵌方案、Apple 内嵌或系统 app 路径、每种模式允许的加密等级与网络可达要求；`cargo test -p screenbridge-core`、license 检查脚本和设计矩阵均通过后才继续实现。
- [x] 2.1 新增向后兼容的协议和 target 模型，旧配置缺少协议字段时默认为 ScreenBridge；用 Rust 序列化测试验证既有设备、网络路径和 ScreenBridge 凭据不变。
- [x] 2.2 定义 connector capability 与状态接口，统一连接中、已连接、失败、断开、frame/input、显示器和重连能力；以 fake connector 测试能力限制、失败原因保留和状态转换。
- [x] 2.3 在 Windows GPUI 与 macOS 主窗口增加独立的协议选择和目标字段，按目标类型显示 host/port/username/password 提示；跑 UI 测试、Swift parse 和桌面构建确认用户切协议时不会隐式改变 network path。
- [ ] 3.1 将经 1.1 验证的 IronRDP 客户端接入共享 connector adapter，映射图像更新和 Set-1/HID 输入到 Windows 与 macOS desktop viewer；用本机测试 endpoint 验证认证后收到首帧、输入生效、缩放/断线状态正确。
- [x] 3.2 仅启用经验证的 CredSSP/NLA 握手（禁用 RDP legacy TLS-only/Standard security negotiation），使用 rustls strict 校验与 endpoint-scoped 证书确认，实施凭据隔离和脱敏日志；对不支持该握手或不能验证证书的服务端 fail closed，并测试该拒绝路径。2026-12-14 复跑 connector 43项测试全通过；产品入口、证书确认UI和真实Windows endpoint仍pending，见[兼容协议 tasks](../openspec/changes/compatibility-protocol-connectors/tasks.md)。
- [ ] 3.3 为 Windows Home、RDP 服务关闭/防火墙阻断、凭据错误和未信任证书添加中文说明与帮助文档；运行 Windows/macOS 单测和构建验证 UI 不声称 ScreenBridge 文件、剪贴板或隐私屏功能可用。
  - 2026-12-14T06:28Z 最新 dirty 源码的 RDP connector 与完整 client Windows GNU `cargo check --tests` 通过；此项只编译测试源码，未链接或运行 Windows 测试，候选 viewer 仍显示未接入的 dead-code warnings，详见[交叉检查记录](../openspec/changes/compatibility-protocol-connectors/windows-gnu-cross-check-2026-12-14.md)。原生 Windows UI/runtime 和真实 endpoint 验收仍 pending。
- [ ] 4.1 实现基于 1.2 结果的 Apple connector：只使用经验证的全会话加密安全类型；若 macOS 目标只提供无法满足策略的 RFB type，显示明确的安全原因，并按设计启动系统 `vnc://` handler 或拒绝连接，不复用 type 30 未加密 framebuffer/input。
- [ ] 4.2 把 framebuffer、键鼠、分辨率和连接状态映射到 ScreenBridge desktop viewer；在 macOS 与 Windows viewer 上跑受控 Mac endpoint 实测，覆盖授权账号、错误凭据、锁屏、服务未启用和会话断开。
- [ ] 4.3 记录 Apple Silicon 高性能共享与普通 RFB 的独立能力，不把 HPS 承诺给 Windows viewer；更新隐私/安全说明并通过 Apple connector 自动化测试和桌面 CI。
- [x] 5.1 为各 connector 声明可用路径；对当前没有兼容目标端 signaling/gateway 的 RDP 和 Apple 会话，选择自托管 ICE/TURN 时显示 unsupported，不误报互联网直连/中继；测试不发生 ScreenBridge 协议回退。
- [ ] 5.2 完成协议选择、凭据隔离、会话能力和错误场景的 Windows/macOS 集成测试；重跑 ScreenBridge LAN v3、ICE direct、TURN relay、iOS/Android 控制端 CI 并验证默认 ScreenBridge 连接未回归。
- [ ] 5.3 更新 README 和连接指南，列出 Windows/macOS host prerequisites、认证数据流、Apple/VNC 安全模式、直接可达性和本 change 实际支持矩阵；运行 OpenSpec strict 和 `git diff --check`，提交单独 change。

### 4K、高刷新率与编码评估

来源：[media-quality-validation](../openspec/changes/media-quality-validation/tasks.md)。

- [x] 1.1 盘点可用 Windows/macOS host 与 viewer 硬件、显示器、系统/驱动、codec 和网络接口；新增带版本的测试矩阵模板及 unsupported/skipped 标注规则，并用一份现有 self-test 报告验证模板。
- [x] 1.2 审阅 Mac self-test、Windows encoder/decoder telemetry、viewer 统计和 `--headless` 输出；定义统一测量格式，覆盖请求/协商的分辨率、FPS、codec、首帧、编码耗时、实际收帧/显示帧、丢帧、端到端 p50/p95、流量、CPU/GPU/内存、功耗与热状态。不可观测指标必须标为未测，不得估算；增加 schema/parser 测试和脱敏样例。
- [x] 1.3 只为报告缺少的测量项增加可选 machine-readable benchmark 输出，不改变正常会话默认行为；用测试验证单位、缺项、隐私脱敏和报告解析。
- [ ] 2.1 在真实设备运行 4K@60 基线，测试可用的 H.264/HEVC 协商组合；逐次记录 host/viewer 型号、显示模式、协商分辨率/FPS/codec、首帧、编码/解码耗时、丢帧、流量、资源及热状态。硬件不支持的组合明确标记 unsupported 或 skipped，不计为通过。
- [ ] 2.2 在真实桌面 host/viewer 测试各设备支持的最高刷新档，至少评估 1440p@120/144 与 1080p@144；记录请求和实际 FPS、编码器/解码器、延迟及网络条件，不将单一 GPU 结果泛化到其他设备。
- [ ] 2.3 对选定的 4K/高刷 host profile 运行 30 分钟持续会话，记录热降频、FPS/延迟漂移、内存增长、编码失败/恢复与供电状态；有线基线、Wi-Fi 和公网场景分别建档。
- [ ] 2.4 为新增 telemetry/benchmark 行为补充针对性回归测试，运行 Mac self-test 与可用 Windows/macOS 构建测试，并将脱敏的真实设备矩阵和报告附入 change。
- [x] 3.1 调研 AV1 在 Windows、macOS 与移动 viewer 的编解码 API、硬件覆盖、最低系统/GPU、低延迟模式、profile/bit-depth 兼容性、依赖许可证、打包和专利/分发约束；形成带来源的 host-to-viewer 支持矩阵。
- [ ] 3.2 在可用的兼容真机上以同一内容和网络测量 AV1 相对 H.264/HEVC 的画质、码率、首帧/编码/解码延迟、CPU/GPU 与功耗；缺失硬件的路径保留未测，并产出 go/no-go 决策。该任务不把 AV1 加入运行时协商。
- [x] 3.3 评估 ProRes 用于交互式远控时的编码/解码延迟、码率、资源功耗、硬件覆盖和剪辑工作流收益；形成采纳或不采纳的证据记录，不添加 ProRes 实现或依赖。
- [x] 4.1 根据已验证设备结果更新 README 与 codec 决策记录，列出真实 4K/高帧率表现、平台限制、AV1/ProRes 结论和未覆盖硬件；运行 OpenSpec strict 与 `git diff --check`。已新增[2026-12-13 媒体路线图快照](../openspec/changes/media-quality-validation/evidence/media-roadmap-2026-12-13.md)，明确真实Android部分结果与桌面4K/高刷未测范围；最新OpenSpec strict10项及diff-check通过。

### 生产部署与最终交付

来源：[production-deployment-and-delivery-acceptance](../openspec/changes/production-deployment-and-delivery-acceptance/tasks.md)。

- [x] 1.1 增加不输出 secret 值的 production config preflight，验证必填 DNS 名、HTTPS/TURN 证书与有效期、TURN public IP、共享密钥存在性、Compose 插值和所需 TCP/UDP 端口声明；用缺失/错误/通过样例测试每项结果，确认 `.env`、证书私钥和共享密钥不进入 stdout、Git 或测试报告。
- [x] 1.2 为 signaling `/healthz`、Caddy WSS、coturn readiness 分开定义探测结果及中文故障说明；在可丢弃本地 Compose 栈运行服务健康、WSS 握手和错误配置测试，并确认报告不会宣称公网路径或 ICE 会话已通过。
- [x] 1.3 测试 disposable Compose stack 的容器重启/重建与信令进程重启：旧一次性邀请和房间队列消失、新邀请可建立、health 恢复；交付不含秘密的重启检查记录和运维手册。
- [ ] 2.1 在操作员拥有的公网主机和 DNS 上按文档部署 release-tag 对应 signaling/Caddy/coturn，验证证书链、SAN、有效期、外部 IPv4 映射、所需 TCP/UDP 防火墙端口及重启策略；保存脱敏拓扑、镜像/commit/tag 和外部探测证据，不把本机 Compose 测试替代为生产验收。
- [ ] 2.2 使用至少两个不同网络上的真实 viewer/host 完成 HTTPS/WSS、限时一次性 invite、有效会话握手、错误/过期/重用 invite 拒绝及重新邀请；记录实际 ScreenBridge PAKE 成功与断开结果，确认 signaling 日志/存储不含邀请码明文、连接密码或远控载荷。
- [ ] 2.3 用受控公网 endpoint 分别强制 ICE direct 和 TURN-only，验证 UI/会话报告的路径与实际 nominated candidate 一致、TURN-only 无 peer direct candidate、relay 仅转发加密会话；记录区域、NAT、防火墙、网络类型、时延/丢包和失败阶段。
- [ ] 3.1 在真实部署持有未完成 invite 时重启 signaling、重启 coturn 并重启主机/容器，验证旧房间不会恢复、客户端得到可理解的中断原因、新会话可重新建立；记录服务恢复时间与新 invite/direct/relay 冒烟结果。
- [x] 3.2 在测试/预生产部署执行 TURN shared-secret 轮换，确认 signaling 与 coturn 同步切换、新短时凭证可用且旧凭证最多在配置有效期后失效；演练错误半同步时的回滚，检查秘密不进入 shell history、logs、artifact 或仓库。
- [x] 3.3 演练 signaling/TURN TLS 证书续期和证书即将过期告警，验证 WSS 与 TURN TLS 在更新前后均可验证、失败时 readiness 提示具体证书问题；交付可复跑的续期/回滚步骤和脱敏结果。真实本地隔离 Caddy/coturn/signaling old→new→rollback 六项检查通过；HTTPS/TURN 临近到期 warning、过期 readiness failure 已实测，targeted preflight/rotation tests 10/11 项通过。该项不包括 ACME 自动续期、公开 DNS/外部路径或外部告警投递，仍作为生产发布环境条件跟踪；详见[证据与范围](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-certificate-rotation-2026-12-13.md)。
- [x] 4.1 为 desktop、Android controller/agent、iOS unsigned IPA 的发布 workflow 生成统一的脱敏 artifact manifest，含版本/tag、平台/变体、SHA-256、签名状态、身份指纹和关联 CI run；用版本不一致、哈希篡改和缺失产物样例验证 release 阻断条件。
- [ ] 4.2 对 Windows installer、macOS app/pkg、Android 两个 flavor 和 iOS IPA 验证版本/身份约束：Android applicationId 与既有签名证书、Apple/Mac bundle IDs、Windows 安装/服务身份及 iOS unsigned 分发提示；实现自动元数据检查，并用各平台配置样例测试输出。
  - 本地已完成 macOS 0.5.0 arm64 App/PKG 实物身份检查，并对当前 Android Debug controller/agent 与 unsigned iOS IPA 重跑只读身份检查。新增 macOS PKG payload、Windows PE/版本资源和 Authenticode 元数据检查器，fixture/source 测试分别10/16/15项通过，CI workflow 已接入 Windows/macOS/iOS/Android 资产检查。Windows 本机无当前 PE/setup；最近可下载的 PR Windows artifact 内是旧名 `uulan.exe`，不作为当前包验收。Android当前仅Debug APK，release signer lineage 和安装升级未验证，因此任务保持 pending。详见[产物检查跟进记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/artifact-identity-followup-2026-12-13.md)。
- [ ] 4.3 在受控 Windows/macOS/Android/iOS 设备或 VM 上从上一受支持发行版本安装候选升级，再验证启动、配置/设备列表保留、权限/签名行为、卸载或回滚指导；不能原位升级的平台须实际验证文档规定的重装/迁移路径并记录版本与设备信息。
- [ ] 5.1 运行并汇总 Windows、macOS、iOS、Android build/test/package CI，以及 LAN v3、ICE direct、TURN relay、Android Agent view-only、RDP/Apple 真实 endpoint 当前可执行矩阵；每行记录 commit/tag、OS/edition、连接路径、结果和未测原因，保留尚未可用的 endpoint/signing 行为 pending。
- [ ] 5.2 准备独立安全审阅包，包含当前威胁边界、会话加密/降级测试、发现与公网 IP 暴露、信令保留策略、TURN 密钥/证书运维、依赖 license/SBOM 及已知限制；由非本实现作者的审阅者记录范围、发现、严重度和修复/接受决定，未审阅不得标为审计通过。
- [ ] 5.3 生成最终 release readiness 报告，分别显示 CI、产物完整性、真实设备、真实公网/兼容 endpoint、升级、运维恢复和独立安全审阅状态；仅在所有声明支持范围均有证据或明确排除后标记矩阵完成，并运行 OpenSpec strict、相关脚本测试和 `git diff --check`。

## 当前推进与外部条件

- 继续执行 Android 真机视频与时间戳复测、iOS 视频 adapter 实现、兼容连接器及发布检查；完成后按原验收条件更新任务，不用代码存在代替验收。
- Windows RDP 与 Apple Screen Sharing 需要可路由的获准真实 endpoint；iOS 真机需要 App 与 Extension 的开发签名；媒体验收需要相应桌面 host/viewer 与高刷显示硬件。
- 真实公网需要操作员控制的主机、DNS、证书和两个不同网络；独立安全审阅需要非本实现作者的审阅者。当前可先完成工具、回归与文档，环境相关门槛继续保留。
- 设备事实、测量范围与交接限制见 [跨设备验收交接](handoff-device-validation.md)。

独立安全审阅的当前资料入口见 [审阅包](security-review-package-v1.md)；源码与运维暴露事实有待处置，内部复核和文档整理不构成独立审计，production 5.2保持未完成。2026-12-14 viewer/host CLI 已拒绝 argv 密码并要求重定向非TTY stdin；RDP PoC 已拒绝密码环境变量并要求有界重定向 stdin。RDP connector release 测试43/43通过、release check 通过；其中为 loopback/本地测试，不代表真实 Windows endpoint。旧 viewer 调用方仍可能在启动时暴露 argv，saved JSON、stdin 上游来源及独立审阅仍 pending。

真实coturn的 [内部relay-only＋PAKE集成](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-coturn-relay-pake-2026-12-13.md) 已通过：实际双端relay、SDP无direct候选、双向控制/分片/合成媒体和严格错误PAKE拒绝，清理完成。公网/设备/UI门槛不变；本机direct signaling回归超时已完成局部诊断：loopback通过、wildcard失败、独立自身UDP超时；根因仍未确认。

历史Android Agent `3aa7cd1cefdada561f03b8aeccec2aa4d856cfc2e14b124c1d3e065ca02662d4`与Mac viewer `cb07354c748342a57e2fcec630b4d09db1121a71c07b52e67e93966a69433c67`仍精确绑定180.802秒真机LAN观测，不向新构建转移。2026-12-14较早的Android Controller/Agent候选SHA为`8b9681d3a981982a1a3ab892af8354bef56e3ef5d017d21dee5d73c960c8e613`和`baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`；当时Agent在BKL-AL20/API29上同Debug signer、同versionCode原位刷新并通过合成app-private哨兵验证，但无媒体观测。随后2026-12-14T06:58Z又重建新Debug APK，当前本地哈希为`423e821531644dfc029bcf0ace7afd34c2537dc9469eb53fa1a765fbfc669fb4`和`4e20f2a21da694d692200227260c96639617805b351b8051c5789c42a189aec9`；这次没有检查或更新物理设备，因此不推断新包为当前安装版本。构建与身份记录见[移动平台构建证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/mobile-platform-builds-2026-12-14.md)。当前Mac release executable target/release/screenbridge SHA为`cd93ee7c487ba9a41579563bb4f37ccb18e6510c8047a2793b559d8ab221dadd`，尚无新媒体运行。已授权的`/Applications/ScreenBridge.app`路径当前缺失，self-test只预检并跳过，不请求授权。最近一次已记录的iOS unsigned IPA SHA为`502ab689cf57114f3b916638088426b2d44eff22cf760d85789feded60d9a14e`；本轮Simulator build没有生成新IPA，也未进行真机安装/Development签名。详见[发布准备度快照](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/release-readiness-2026-12-14.md)。

本轮HUAWEI→Mac实际LAN路径新增ICMP双向可达、但定向合成UDP双向send后对端均未收取的记录；不虚报为ICE失败根因，见 [局部LAN UDP诊断](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/local-lan-udp-path-diagnostic-2026-12-13.md)。

2026-12-14T14:20Z iOS签名准入只读复查：本机有效代码签名identity共1个但Apple Development为0；profiles目录有2个文件但本轮未读取正文，获准的 `/Applications/ScreenBridge.app` 不存在。没有签名或安装/启动App、未触发ReplayKit。摘要见[iOS签名预检](../openspec/changes/mobile-controlled-host-assessment/ios-signing-device-prereq-followup-2026-12-14-1420z.json)，广播实机验收继续pending。

2026-12-14T14:34Z Rex主机只读可用性复查：BFS-windows SSH认证失败且未提供凭据/执行命令；server-node非交互PATH中找不到Rex，未安装远端服务。Windows原生runner仍不可用；BFS SSH握手提示未协商后量子KEX，该提示仅记录为远程管理链路信息，不代表RDP服务状态。脱敏结果见[主机可用性证据](../openspec/changes/compatibility-protocol-connectors/rex-host-availability-followup-2026-12-14.json)。

2026-12-14T14:35Z production 3.3 证书轮换任务已按原验收条件完成：真实隔离 Caddy/coturn/Rust signaling 的旧证书→新证书→回滚演练六项检查通过，临近到期 warning、过期 readiness fail、WSS 与 TURNS Allocate 更新前后验证均有记录；当前 runner SHA 与演练报告一致。`test_preflight.py` 10项、`test_certificate_rotation.py` 11项复跑通过，OpenSpec strict 10/10 与 `git diff --check` 通过。公网 ACME与外部告警投递仍未验证，不提升公网或最终发布状态。未归档计划58/85项完成，整体 goal 仍 active。

2026-12-14T14:41Z 当前本机 production preflight 重跑仍为 `ready=false` / `static_configuration_only`：操作员env、必填公网DNS/WSS/TURN地址、证书路径、公网IPv4和shared secret缺失或无效；Compose端口声明通过。没有部署或探测公网；详细脱敏JSON与preflight源码SHA见[预检跟进](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/current-production-preflight-followup-2026-12-14-1441z.json)。

2026-12-14T14:51Z 当前 RDP connector Rust release 回归43/43通过（库20、PoC8、安全6、诊断9）；包级 rustfmt check 与 `git diff --check` 通过。运行范围是当前 macOS 本机 Rust/loopback，不是 Windows 原生 runner 或真实 RDP endpoint；connector 5.2、production 5.1仍 pending。

2026-12-14T16:03Z ScreenBridge 主机回归复跑：`tools` 测试168/168、`deploy/connectivity` 测试53/53通过；Compose `.env.example` 静态配置解析、OpenSpec strict 10/10 和 `git diff --check` 通过。证据绑定 dirty HEAD `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`，见[本机验证记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/local-validation-2026-12-14-1603z.md)。这不能替代当前 HEAD 的远端CI、签名包/设备升级、4K高刷真机、真实RDP/RFB endpoint、公网部署或独立安全审阅；OpenSpec仍58/85，目标未完成。

2026-12-14T16:09Z 在当前主机再次只读运行 production `preflight.py`：`ready=false`、scope=`static_configuration_only`；缺 operator env、公网 DNS/WSS/TURN 地址、外部 IPv4、有效证书和 shared secret，Compose 文件及 listener 端口声明通过，外部 DNS/WSS/TURN/ICE/PAKE均 `not_checked`。证据[见本机 follow-up](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/current-production-preflight-followup-2026-12-14-1603z.json)。未部署服务或连接公网，5.3继续 pending。

## 2026-12-15 当前工作树跟进

- OpenSpec 未归档路线图仍为 **58/85 项完成**；五个活跃 change 合计 **27 项未完成**：兼容协议 7/15、生产交付 6/15、媒体验证 6/11、移动被控 5/9、Mac 触控板 5/6。完成数仅统计任务复选框，不代表产品交付率。
- RDP 依赖状态以后续 IronRDP 0.13/PDU 0.11.1 证据为准：当前锁图 `rsa 0.10.0`，本轮 cargo-audit fresh scan 为1099个依赖、0 vulnerability、10条 unmaintained、9条 unsound、0 yanked、无 suppression。Windows GNU cross-check 只编译测试源，不代表原生 Windows 测试/安装包或真实 endpoint；RDP 产品入口继续关闭。见[复扫记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rustsec-lockfile-audit-followup-2026-12-15.md)。
- 本轮桌面候选与移动/媒体回归：RDP release tests 43/43、desktop viewer release tests 29/29、AppKit 合成 viewer 74 checks、`ScreenBridgeMac` Swift build 通过；Android Gradle test tasks 为 up-to-date。iOS Broadcast pipeline 55 checks 通过，但只覆盖合成像素、VideoToolbox 和 fixture host。所有这些本机检查均不证明真实 Windows/macOS endpoint、ReplayKit 真机广播或物理呈现。
- Apple connector 进展：macOS 连接表单现允许用户单独请求系统 `com.apple.ScreenSharing` 打开经过校验的无凭据 `vnc://` 目标；不触发屏幕采集、不把 LaunchServices 接受请求当作 Connected，也不声称安全模式/会话加密经过 ScreenBridge 验证。Core/UI release tests 与 macOS client release check 通过；Windows GNU UI 仅交叉编译测试源通过、未在 Windows 执行。RDP 内嵌入口和 Apple 内嵌 RFB 仍关闭；4.1/4.2 的真实 endpoint 与系统 viewer 生命周期验收继续 pending。
- 媒体工具回归33项通过；由于 `/Applications/ScreenBridge.app` 获准 bundle 缺失，Mac self-test 在启动前安全 `skipped`，fresh report 的29项媒体指标全部 `unmeasured`。新增的 M2 4K@60 H.264/HEVC/AV1 比较仅为合成内容的离屏编码/解码边界测试，AV1 仍 no-go pending target-device evidence；不等于真实 4K会话或实时FPS。4K@60真实会话、1440p/1080p高刷新、30分钟热稳定和 AV1 兼容真机对照仍未完成，报告见[本次 skipped 记录](../openspec/changes/media-quality-validation/samples/mac-selftest-2026-12-15-unavailable-app.json)和[4K离屏对照](../openspec/changes/media-quality-validation/evidence/m2-codec-offline-4k60-2026-12-15.md)。
- connectivity 回归53项通过；本机 production preflight 仍 `ready=false`，范围仅为 `static_configuration_only`，外部 DNS/HTTPS/WSS/TURN/ICE 未检查。最新记录在[公网预检报告](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/current-production-preflight-followup-2026-12-15.json)。
- `openspec validate --all --strict` 为10/10，`git diff --check`、3份 workflow `actionlint -ignore SC2046` 和不可变 CI/容器引用清单 `--require-immutable --verify-report` 通过。可路由的 Windows Pro/Server 与受控 Mac endpoint、操作员公网主机/DNS/证书/secrets、跨平台发布签名及升级设备、非实现作者独立审阅者仍是外部依赖；真实设备/公网/兼容路径任务均保持 pending，整体 Goal 继续 active。
- 2026-12-14T18:56Z 本机 macOS release 复验：Core 123、RDP connector 43、UI 21（1 项既有 live-update 测试 ignored）、desktop viewer 29 项通过；Windows 原生测试未运行。release identity source/fixture 测试 15 项通过，当前源码配置审计为 `configuration_valid=true`，但真实 release 签名/安装包与升级仍 `not_checked`。详细范围见[RDP 回归](../openspec/changes/compatibility-protocol-connectors/evidence/rdp-guidance-regression-2026-12-14-1856z.md)和[身份配置复验](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/release-identity-source-validation-2026-12-14-1856z.md)；compatibility 3.3、production 4.2 不变，整体仍58/85。
- Apple compatibility 文档已区分 Apple Silicon HPS 与普通 RFB，并说明安全边界及不支持 Windows HPS；Apple core/UI 自动化回归通过。该项的 Windows/macOS 远端 desktop CI 仍缺，compatibility 4.3 不勾选。
- 2026-12-14T19:05Z 当前本地产物复核：macOS arm64 App/PKG metadata 通过，但分别为 ad-hoc App 与 unsigned PKG；Android Debug 双 flavor metadata/签名结构有效、仅 Debug signer，Release 双 APK 因无签名被拒；iOS unsigned IPA metadata 匹配且无 provisioning profile。当前 Windows ScreenBridge EXE/setup 不存在，磁盘中的 setup 均是历史 nightly/旧 PR artifact。未安装设备或验证升级；production 4.2/4.3 保持 pending，详情见[产物身份复核](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/current-local-artifact-identity-2026-12-14-1905z.md)。
- 2026-12-14T19:07Z 更新[当前发布准备度快照](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/release-readiness-2026-12-15.md)：本机当前 preflight `ready=false`，无操作员公网配置；真实设备、签名升级、endpoint、公网 direct/relay 和独立审阅仍未完成。production 5.3 保持 pending。
- 2026-12-14T19:12Z Android ADB 只读复核：两台物理设备、三台 emulator。HUAWEI BKL-AL20/API29 安装的 Agent SHA `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719` 与本机当前 Debug 候选不同，Agent service 与 MediaProjection 均 inactive；Xiaomi 2107119DC 未安装。未启动/更新/授权设备；没有新媒体或升级验收，见[设备状态复核](../openspec/changes/mobile-controlled-host-assessment/android-device-readonly-status-2026-12-15.md)。
- 2026-12-14T19:25Z 更新[安全审阅包](security-review-package-v1.md)的当前证据索引，明确工作树仍 dirty、Android 截屏授权待用户操作、产物签名/公网/独立 review 缺口及 RSA 历史记录的 supersede 关系。审阅记录表保持 pending；production 5.2 未勾选。
- 2026-12-14T19:30Z Mac14,3 / DELL U2520DR 当前显示模式只读盘点：活动1080p@60Hz；CoreGraphics可枚举4K@60与1440p@60，最高60Hz，当前设备没有120/144Hz模式。故该显示器无法承担media 2.2要求的高刷档，但不推断产品unsupported；4K@60会话仍未测。证据见[显示模式盘点](../openspec/changes/media-quality-validation/evidence/current-mac-display-modes-2026-12-14-1930z.md)。
- 2026-12-14T19:32Z 新一轮只读准入检查：BFS-windows SSH 认证失败、server-node 无 Rex；本机 Apple Development identity 仍为0，profile 文件计数2但未读内容，获准 Mac bundle 缺失。没有远程执行、签名、安装或请求设备授权；详见[准入复核](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/current-external-runner-prerequisites-2026-12-14-1932z.md)。
- 2026-12-14T19:39Z Windows GNU `cargo check --tests` 在本机 macOS 上对 RDP connector 与完整 ScreenBridge client 复跑通过，包含 candidate Win32 renderer/window 源码；未链接/执行 Windows 测试或包，保留 dead-code warnings。详见[交叉编译记录](../openspec/changes/compatibility-protocol-connectors/windows-gnu-cross-check-2026-12-14-1939z.md)；Windows 原生 CI与RDP endpoint仍pending。
- 2026-12-14T19:49Z Android `tools/build-android.sh` 完整通过；Controller/Agent Debug 单测强制重跑各55/55通过，新的 APK ID/version/build 匹配源码但签名仅 Debug signer。Android FFI双ABI/source inventory、16 KiB native对齐，iOS Broadcast fixture55项与Simulator unsigned build通过。未安装/启动设备，未签名或运行ReplayKit；详情见[移动本机验证记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/mobile-local-validation-2026-12-14-1949z.md)。
- 2026-12-14T19:55Z ADB 当前列出 Xiaomi 一台及 emulator 三台；HUAWEI BKL-AL20/API29 不在线，无法复核其当前已安装 Agent 哈希或采集服务状态。只读记录见[设备断连复核](../openspec/changes/mobile-controlled-host-assessment/android-device-readonly-disconnect-2026-12-14-1955z.md)，旧设备快照不延用为当前状态。
- 2026-12-14T20:09Z Xiaomi 2107119DC/API34 首次安装当前 Agent Debug APK并启动 MainActivity 成功，installed SHA匹配候选 `49edd70a…bc8ec8c`；MediaProjection和MobileHostService保持inactive。未授权屏幕采集或连接viewer；设备安装/startup证据不等于升级或媒体验收，详见[记录](../openspec/changes/mobile-controlled-host-assessment/android-xiaomi-agent-install-launch-2026-12-14-2009z.md)。
- 2026-12-14T20:11Z 安装后的只读状态仍为 MediaProjection/Agent service inactive；Android `POST_NOTIFICATION` app-op 为 `ignore`，未代点权限提示。当前只证明真实 Android 14 设备的新 Debug Agent 安装及 Activity 启动，不证明系统录屏、LAN viewer、升级迁移或 release 签名。
- 2026-12-14T20:28Z Android Agent 凭据明文屏幕暴露已本机修复并测试：默认遮罩、启动屏幕采集前提交遮罩帧并清除仅匹配自身的剪贴板密码、共享时隐藏显示/复制。双flavor单测各57/57及APK构建通过；Xiaomi真机更新到Agent SHA `10b473eb9e143a42fee304438584c940938a5f7e515b63c6d667be93eb27a7c0`并启动成功，MediaProjection/服务仍inactive。未连接viewer或采集屏幕，详见[凭据安全/设备复核](../openspec/changes/mobile-controlled-host-assessment/android-agent-credential-capture-safety-2026-12-14-2028z.md)。
- 2026-12-14T20:28Z 修复 Android Agent 捕获前的控制密码明文显示：密码默认遮罩、仅 stopped 状态可显式显示/复制，开始投屏前刷新为遮罩并清除精确匹配的自身剪贴板副本，共享态无密码控件。Xiaomi 2107119DC/API34 已更新到新Debug APK SHA `10b473eb9e143a42fee304438584c940938a5f7e515b63c6d667be93eb27a7c0`并启动；MediaProjection/service inactive。详见[凭据安全/设备回归](../openspec/changes/mobile-controlled-host-assessment/android-agent-credential-capture-safety-2026-12-14-2028z.md)。
- 2026-12-14T20:39Z 按用户要求再次对 Xiaomi Agent 执行 `adb install -r`，安装成功；重拉安装后 `base.apk` 与本机候选逐字节相同，SHA-256 `10b473eb…27a7c0`。firstInstallTime 保持不变，未启动采集或 viewer；详见[覆盖安装记录](../openspec/changes/mobile-controlled-host-assessment/android-xiaomi-agent-install-launch-2026-12-14-2009z.md)。
- 2026-12-14T20:51Z 四平台 identity source/fixture、mobile artifact 与 desktop artifact 测试15/17/10项通过；当前 Android Debug signer仅属Debug、Mac App ad-hoc/PKG unsigned、iOS IPA unsigned且无provisioning。`dist`中发现的旧 Windows nightly setup 解包后含 `uulan.exe`，不是可验收的 ScreenBridge 产物；当前 Windows release artifact、Android既有release signer、iOS provisioning/升级证据仍缺，production 4.2 pending，细节见对应[任务记录](../openspec/changes/production-deployment-and-delivery-acceptance/tasks.md)。
- 2026-12-14T20:59Z Xiaomi 真机显示/codec 配置只读盘点：内屏1080×2400、活动60Hz/支持90Hz；ROM静态声明H.264/HEVC 4K performance-point，但HEVC 4K measured-frame-rate元数据为11–25fps，存在配置声明差异，不能视作实测。无ScreenBridge MediaProjection或host service，录屏AppOp仍为默认ignore；未启动采集或连接viewer。详见[设备能力记录](../openspec/changes/mobile-controlled-host-assessment/android-xiaomi-display-codec-capability-2026-12-15.md)，Android Agent帧路径与性能2.2仍pending。
- 2026-12-14T21:56Z 本机平台复验：Rust workspace 252项通过/1项既有 ignored，Android两flavor单测强制重跑各57/57，iOS Simulator App+Broadcast build与ReplayKit fixture55项通过，tools168项、connectivity53项通过，OpenSpec strict10/10。修复本机 direct signaling 测试把全接口候选竞态混入 loopback PAKE合约的问题，并改进只含传输枚举的超时诊断；wildcard生产候选探针仍单独检查并通过。当前 iPhone DDI tunnel disconnected、Apple Development identity/profile均0；Android未授权MediaProjection。公网、真机媒体、Windows runner和兼容endpoint仍pending，详见[验证记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/screenbridge-local-validation-2026-12-15-2156z.md)。OpenSpec仍 **58/85**，5个活跃change共27项未完成。
- 2026-12-14T22:24Z 在当前工作树重跑 disposable Compose `local_stack_smoke.py --restart-checks`：signaling health、Caddy TLS/WSS 101、coturn STUN readiness、错误 secret 拒绝及 signaling restart/recreate 全通过，cleanup完成；本机恢复3324/10297 ms。该结果仅为 local_service_readiness，公网DNS/WSS/TURN allocation/ICE/PAKE仍未检查。详见[恢复跟进](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/local-stack-recovery-followup-2026-12-15-2224z.md)。
- 2026-12-14T22:30Z 当前源码真实隔离证书轮换复验：Caddy 2.10、coturn 4.6.3、signaling 在无宿主 published ports 的 internal network 中完成 old→renewed→rollback；每阶段真实 WSS 101、signaling invite/peer-ready 与 TURNS Allocate/MESSAGE-INTEGRITY 通过，过期 warning/readiness fail 语义通过，cleanup完成。该结果只覆盖本地测试证书和本地服务，不证明公网 DNS/ACME/外部告警/生产会话。详见[证书轮换复验](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/local-certificate-rotation-followup-2026-12-15-2230z.md)。
- 2026-12-14T22:35Z 当前 signaling/coturn shared-secret 快速轮换复验：旧/新/回滚凭据的真实 host/viewer allocation、半同步拒绝、MESSAGE-INTEGRITY和隔离清理通过；因显式跳过600秒 expiry，脚本 `ready=false` 且该项 `not_checked`，不冒充生命周期验收。详见[轮换跟进](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/local-turn-rotation-followup-2026-12-15-2235z.md)。
- 2026-12-14T22:50Z 完整默认600秒 shared-secret 生命周期复验：旧 host/viewer 凭据在实际等待600.609秒、签发至检查603.040秒后均401拒绝；expiry后新凭据重新Allocate并通过MESSAGE-INTEGRITY，轮换/回滚/隔离清理全部通过。仅是本地无published ports部署，不代表公网/ICE/PAKE/生产secret。详见[600秒轮换记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/local-turn-rotation-expiry-2026-12-15-2250z.md)。
- 2026-12-14T22:57Z 当前 coturn relay-only/PAKE probe 通过：双方 actual nominated local/remote 均为 relay，candidate counts 各 relay=2 且无 host/srflx/prflx，PAKE、双向加密 control/media、40KiB fragmentation和错误PAKE拒绝通过，cleanup完成。仅覆盖 internal Docker network，无公网DNS/WSS/NAT/设备/UI/性能证据。详见[relay/PAKE跟进](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/local-coturn-relay-pake-followup-2026-12-15-2257z.md)。
- 2026-12-14T23:01Z 当前 Mac `dist/ScreenBridge.app` 的媒体 benchmark 显式运行后因 Screen Recording preflight 返回 exit 2；生成的报告通过 parser，4K@60请求/设备元数据保留、29项媒体指标均为 `unmeasured`，未启动媒体捕获或复用旧 telemetry。详见[当前 skipped 报告](../openspec/changes/media-quality-validation/samples/mac-selftest-2026-12-15-current.json)，真实4K/高刷/持续稳定性仍pending。
- 2026-12-14T23:07Z 当前工作树完整 tools 回归 **168项通过**，覆盖 codec/media report/benchmark、artifact identity、发布 manifest、RFB probe、依赖 inventory 与安全边界；新增 skipped 媒体报告未造成回归。该套测试仍不替代真实屏幕采集、签名产物、设备升级或兼容 endpoint，相关任务继续 pending。
- 2026-12-14T23:17Z 当前源码 Mac14,3/M2 离屏4K@60 codec对照更新：H.264硬件43.75fps、HEVC硬件62.00fps、AV1软件35.16fps；PSNR/SSIM、实际码率与AV1 preset映射均记录，未测viewer/网络/物理显示/逐帧延迟/GPU/功耗/热稳定/跨端硬件。运行时AV1继续no-go，详见[当前4K codec报告](../openspec/changes/media-quality-validation/evidence/m2-codec-offline-4k60-2026-12-15-current.md)。
- 2026-12-14T23:24Z 当前 Windows GNU 交叉检查使用一次性 Zig/LLVM wrappers：RDP connector、UI和完整 client 的 `cargo check --tests --target x86_64-pc-windows-gnu` 均通过；直接命令因缺 MinGW gcc失败，wrapper随后清理。该结果只编译源码/测试源，不运行 Windows tests、生成安装包或连接 RDP endpoint。详见[Windows GNU跟进](../openspec/changes/compatibility-protocol-connectors/windows-gnu-cross-check-2026-12-15-2324z.md)。
- 2026-12-14T23:28Z 当前 iOS device target unsigned build 通过：Xcode 26.2/iPhoneOS SDK 26.2 generic build生成 App 与 Broadcast Extension arm64 Mach-O；代码签名明确缺失，未安装/启动 iPhone或触发ReplayKit。该证据只补 device SDK 编译，不完成 Development signing、DDI、真机广播、收流、功耗或分发。详见[iOS device target记录](../openspec/changes/mobile-controlled-host-assessment/ios-device-target-build-2026-12-15-2328z.md)。
- 2026-12-15T01:14Z 兼容 endpoint 只读复核：Mac RFB probe 连接超时，未读取 banner/安全类型；Windows RDP TCP connect 超时，未发送协议数据。未提供凭据、未选择安全模式、未启动会话；不能判断服务、防火墙或系统版本，真实兼容验收继续 pending。详见[endpoint reachability resume](../openspec/changes/compatibility-protocol-connectors/endpoint-reachability-resume-2026-12-15.md)。
- 2026-12-14T23:31Z Xiaomi Agent 当前候选执行 `adb install -r` 成功；安装后 base.apk SHA与本地 `10b473eb…27a7c0` 完全匹配，lastUpdateTime刷新。设备上的 MediaProjection 条目属于系统 `com.xiaomi.mirror`，不是 ScreenBridge Agent；Agent service未运行，本轮未请求录屏或连接viewer。详见[当前覆盖安装复验](../openspec/changes/mobile-controlled-host-assessment/android-xiaomi-agent-reinstall-followup-2026-12-15-2331z.md)。
- 2026-12-14T23:15Z 当前桌面候选回归：`tools/test-connector-viewer.sh` 合成 viewer fixture **74 checks**、`tools/test-mac-trackpad.sh` TP1/AppKit/shortcut 检查通过，`cargo +1.100.1 test --release -p screenbridge` **29/29**通过。输出明确保留 physical presentation、键盘映射、真实兼容 endpoint 与应用响应为未验证；相关 connector/trackpad 真机任务不勾选。
