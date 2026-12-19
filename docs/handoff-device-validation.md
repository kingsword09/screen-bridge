# ScreenBridge 跨设备验收交接

本 handoff 延续 Codex 会话 [`01a264ae-24cb-7832-bff2-86cdab201cc5`](codex://threads/01a264ae-24cb-7832-bff2-86cdab201cc5) 的整体目标：交付安全的自托管跨平台远控，并按平台实际能力支持移动设备被控评估、Windows RDP 和 Apple Screen Sharing；协议选择必须独立于网络路径，不能因连接失败降级到其他协议或把兼容协议伪装成 ScreenBridge ICE/TURN。

完整验收标准以活跃 OpenSpec change 为准：[`mobile-controlled-host-assessment`](../openspec/changes/mobile-controlled-host-assessment/tasks.md)、[`mobile-mac-trackpad`](../openspec/changes/mobile-mac-trackpad/tasks.md)、[`compatibility-protocol-connectors`](../openspec/changes/compatibility-protocol-connectors/tasks.md)、[`media-quality-validation`](../openspec/changes/media-quality-validation/tasks.md) 与 [`production-deployment-and-delivery-acceptance`](../openspec/changes/production-deployment-and-delivery-acceptance/tasks.md)。本文件集中记录接手环境、证据和设备相关阻塞，不替代 change 中的任务清单。

## 接手位置

- 仓库：`kingsword09/screen-bridge`
- 分支：`codex/self-hosted-connectivity`
- 当前检查基线：`abc37f2123c6`（本地HEAD；工作树含未提交实现与验收文件，不能重置或用远端覆盖）
- 当前工作目录：`/Users/kingsword09/Documents/code/ai/screen-bridge`。
- Android CI：run [48813831337](https://github.com/kingsword09/screen-bridge/actions/runs/48813831337) 通过；包含 Rust Android FFI 构建、controller/agent 单测、两个 Debug APK 构建，以及合并 manifest 的 MediaProjection 权限隔离检查。

## 整体进度

截至 2026-12-15，未归档计划合计 58/85 项完成、27 项未完成；计入已归档的安全会话 12/12 项后，共 70/97 项完成。立项目标、所有完成与未完成任务逐项列在 [完整任务总表](project-status.md)。数量只反映任务复选框，不能作为产品完成百分比。

| OpenSpec change | 状态 | 已完成 | 尚余 |
|---|---:|---:|---|
| bootstrap-screenbridge-foundation | complete | 8/8 | 0 |
| self-hosted-internet-connectivity | complete | 7/7 | 0 |
| connection-mode-status | complete | 7/7 | 0 |
| screenbridge-internal-rebrand | complete | 7/7 | 0 |
| mobile-controlled-host-assessment | in progress | 5/9 | 4 |
| mobile-mac-trackpad | in progress | 5/6 | 1 |
| compatibility-protocol-connectors | in progress | 7/15 | 8 |
| media-quality-validation | in progress | 6/11 | 5 |
| production-deployment-and-delivery-acceptance | in progress | 6/15 | 9 |

此前完成的安全会话、局域网连接、自托管信令/ICE/TURN、状态显示和品牌 change 不需要重做。新增路线图已完成媒体测量工具、生产配置预检、本地服务探测/恢复、随机opaque TURN用户名模型下的隔离密钥轮换复验和发布产物完整性检查；后续仍需处理真实媒体验收、移动广播链路、RDP/Apple connector、真实公网运维和最终跨端交付验收。源码配置与实际移动Debug/unsigned产物身份已检查；release签名血缘、设备升级和独立安全审阅仍未验收，见 [12-13发布准备度快照](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/release-readiness-2026-12-13.md)。

手机控制远端 Mac 的[多指手势](mobile-mac-trackpad.md)已接入 Android 和 iOS，完成构建、加密回环及 Mac 测试进程事件投递验证。真机应用响应、系统拦截和手感仍待验收。移动被控端采集能力单独跟踪。

## 已有验证与限制

- Android Agent 已有 MediaProjection → MediaCodec H.264 → v3 view-only host 原型。OpenSpec 2.1/2.3 已完成；BKL-AL20 真机覆盖授权和显式停止，API35 模拟器覆盖后台、旋转，以及正常系统授权的第二投射触发系统撤权：Agent 报告 stopped/撤权原因，FGS、VirtualDisplay 与 MediaProjection 释放。该撤权结果不泛化为 HUAWEI ROM 实测。触控/键盘分别报告 unsupported；授权拒绝、系统撤权和用户显式停止的状态决策有单测和权限说明。
- Android 2.2 是视频原型验收：H.264 800×1600@30目标、4000kbps，音频/输入/文件/剪贴板均关闭。新增 Surface PTS 时钟转换与编码前30fps限制后，BKL-AL20→Mac真实LAN收流通过；44.06秒资源样本中的41窗口最高26.1fps，Surface提交到收齐的非空窗口均值平均22.395ms，CPU按8核归一化3.628%，PSS约91.3→93.6MiB。旧0.73ms漏计编码，不能作为采集延迟证据。重建后原生viewer另取得21采样，135帧收到并提交显示层、ready/visible、decode失败0；供电状态不能推导功耗，物理显示帧/e2e仍未测，2.2保持未完成。详细数值、原生viewer旧观察与新采样缺项见 [Android 视频设备观测](../openspec/changes/mobile-controlled-host-assessment/android-video-observation-2026-12-12.md)。
- Android 时间戳/帧率修复已在当前工作树复核并构建：`SurfacePresentationClock` 采用 Android PTS 到 native monotonic 的括号校准，并拒绝不可靠或倒退时间；MediaCodec Surface 同时设置 `KEY_FRAME_RATE` 与 `KEY_MAX_FPS_TO_ENCODER`。2026-12-14T06:58Z 最新本地 Controller/Agent Debug APK SHA-256 分别为 `423e821531644dfc029bcf0ace7afd34c2537dc9469eb53fa1a765fbfc669fb4` / `4e20f2a21da694d692200227260c96639617805b351b8051c5789c42a189aec9`。180.802秒真机LAN观测仍绑定旧 Agent `3aa7cd1cefdada561f03b8aeccec2aa4d856cfc2e14b124c1d3e065ca02662d4`；该数据不能继承到任何后续APK。此前 SHA `baa87a60…ae719` 的Agent已完成真机同Debug签名/同version code刷新和合成 app-private 哨兵检查，但本轮新构建后没有读取设备安装状态或重装新包；详见[刷新设备记录](../openspec/changes/mobile-controlled-host-assessment/android-debug-update-install-2026-12-14.json)与[当前本地构建证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/mobile-platform-builds-2026-12-14.md)。没有启动应用或进行录屏/媒体测试。物理显示、端到端延迟、功耗和持续热状态仍未测。
- 本轮获准的三分钟Android→Mac原生Viewer测试完成：180.249秒、179窗口全部visible/ready，665帧收到并提交显示层、decode失败0；CPU按8核归一化2.9744%，PSS约93.3→97.3MiB，AC供电、电量100%、温度30→31°C。停止后projection=null、双端进程退出、临时配置删除；物理显示/e2e/功耗仍未测。证据绑定已安装Agent SHA-256 99784fbd…6947，与当时本地构建7d2495da…3207不同；warm会话与实际UTC见 [三分钟真机观测](../openspec/changes/mobile-controlled-host-assessment/android-native-observation-2026-12-13.md)，不得据此完成新APK设备验收。
- 截至 2026-12-13T01:36:13Z 的最新本地Debug Agent产物观测为独立180.802秒真机LAN复测，见[结构化观测](../openspec/changes/mobile-controlled-host-assessment/android-final-agent-artifact-observation-2026-12-13.json)：HUAWEI BKL-AL20/API29中installed Agent SHA-256 3aa7cd1cefdada561f03b8aeccec2aa4d856cfc2e14b124c1d3e065ca02662d4 与当时最终本地APK一致，Mac viewer SHA-256 cb07354c748342a57e2fcec630b4d09db1121a71c07b52e67e93966a69433c67；用户经正常Android系统提示授权。此前 fbc0/cc53 的180.714秒观测发生于2026-12-12T22:50:51Z，保留为不同产物的独立记录。最新样本178次采样全部visible/ready，656帧收到并提交显示层，decode0；CPU按8核归一化3.7707%，PSS87,747→94,945KiB，AC供电、电量100%、温度30→31°C。测试内容为设置页约每15秒ADB滚动，不是持续运动负载；首ready 1224.953ms是一秒轮询下的warm观察。结束后projection=null、双端进程退出、隔离配置删除、failures=[]。物理显示/e2e/功耗仍unmeasured，不能外推正式升级、release signer、持续30fps或热稳定；历史观测按各自哈希保留。
- 已修复共享时沿用静态“需要授权”文案与停止后指标未标历史的问题；新增5项状态测试，controller/agent各50项单测、双Kotlin编译与Debug APK通过。新Agent fbc01c12…caf3在BKL原位覆盖安装成功且已安装hash匹配；25.758秒原生复测22窗口/46帧提交/解码失败0，App按钮停止后projection=null且FGS释放，设备显示本次已授权/停止后历史快照。详见 [更新包状态复测](../openspec/changes/mobile-controlled-host-assessment/android-ui-recheck-2026-12-13.md)；不是正式升级验收，亦不与三分钟旧包样本合并。
- 媒体设备矩阵、schema/parser 和可选 benchmark wrapper 分别见 [`device-matrix-v1.md`](../openspec/changes/media-quality-validation/device-matrix-v1.md)、[`measurement-report-v1.schema.json`](../openspec/changes/media-quality-validation/measurement-report-v1.schema.json) 和 [`tools/media_benchmark.py`](../tools/media_benchmark.py)。Mac M2 对同机4K@60 HEVC loopback曾有局部数据，但整套self-test未完成。用户指定授权路径 `/Applications/ScreenBridge.app` 当前缺失；workspace `dist/ScreenBridge.app` 为 ad-hoc 身份。self-test 缺授权时现只预检并跳过，不再主动请求系统授权；本轮只重编译，未运行媒体路径。loopback与缺项 `unmeasured` 不计作跨设备验收。Windows、1440p@120/144、1080p@144、高负载持续热状态、Wi-Fi/公网仍未测。
- AV1 API/许可证与分发矩阵见 [`av1-host-viewer-matrix-v1.md`](../openspec/changes/media-quality-validation/av1-host-viewer-matrix-v1.md)，ProRes 当前 no-go 及重开门槛见 [`prores-interactive-decision-v1.md`](../openspec/changes/media-quality-validation/prores-interactive-decision-v1.md)。两者都未加入运行时；已完成 [M2短时离屏codec对照](../openspec/changes/media-quality-validation/evidence/m2-codec-offline-2026-12-13.md)：H.264/HEVC硬件与软件SVT-AV1各三轮合成720p30/2秒；另有[4K@60本机H.264/HEVC离屏吞吐边界检查](../openspec/changes/media-quality-validation/evidence/m2-codec-offline-4k60-2026-12-13.md)。这些不是ScreenBridge端到端、物理显示、功耗或目标真机结果；AV1目标设备同条件对照仍未执行，真实4K@60桌面任务仍pending。
- iOS 已实现由 Broadcast Upload Extension 直接持有的 ReplayKit视频→缩放→H.264→Annex-B→v3 host adapter；App Group仅非敏感配置/状态，共享Keychain一次性传递凭据；App按本扩展会话匹配的五秒双时钟心跳判断状态，其他录屏不会被当作本会话。28项离屏编码/状态检查和Simulator Swift typecheck通过，Rust 1.100.1 的 device/simulator FFI、Xcode Simulator整合构建及unsigned device archive/IPA（0.1.0/build100）通过；fixture不能代替真实v3和ReplayKit生命周期。iOS输入/音频仍unsupported；真实开始/停止/异常退出、收流与功耗/分发仍待合法签名后的设备验收，见 [iOS广播实验](../mobile/ios/BROADCAST-EXPERIMENT.md)。
- IronRDP low-level PoC及候选共享DesktopConnector adapter之前的release复核通过40项测试；2026-12-14 最新connector release测试43/43通过、release check通过，新增PoC stdin凭据输入、旧环境变量拒绝和脱敏回归（lib20、PoC8、安全6、诊断9）。`screenbridge-core` 123项、desktop client 24项、UI20项（另1项既有live-update测试ignored）；合成viewer fixture 67 checks通过。本地TLS/loopback不等于真实Windows验收。RDP license graph macOS 334包、Windows MSVC 345包有permissive SPDX选项（含core与dev测试依赖），不代表许可全文审阅。缺真实 Windows Pro/Server endpoint 的 CredSSP/NLA、TLS/证书、首帧、输入、错误凭据和断线验收。
- 受控 Mac `192.168.1.102:5900` 通告 RFB `003.889` 安全类型 `30/33/35/36`，没有 VNCAuth type 2。用户已用 macOS 原生 Screen Sharing 成功连接；当前会话协商类型及认证后 framebuffer/input 是否加密仍未确认。控制端当前无 packet-capture 权限。
- 证书隔离真栈演练已完成：真实Rust signaling、Caddy2.10、coturn4.6.3在内部无发布端口网络中通过旧→新→回滚，三阶段均验证TLS链/SAN/有效期、真实invite及两peer WSS、TURNS Allocate与实际服务叶证书匹配。6项运行检查通过、容器与网络清理；connectivity42项回归通过。见 [结构化证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-certificate-rotation-2026-12-13.json)。这不证明公网/ACME自动续期或外部告警投递，production3.3仍未完成。
- 本轮connector本地安全/取消修复及跨目标检查见 [边界记录](../openspec/changes/compatibility-protocol-connectors/local-boundary-validation-2026-12-13.md)：RDP40项测试、core123、UI20+1ignored；完整 `screenbridge` client、共享 UI 和 RDP connector 的历史 Windows GNU cargo check 使用系统已有 Zig0.16.0/LLVM22.1.7及临时 wrappers，不是 Windows binary/package/runtime 检查；renderer 与 connector factory 尚有 dead-code warnings，反映候选代码未接入产品。Windows MSVC 编译仍缺 SDK/C headers。Rex 中已登记的 BFS-windows 本轮报告 `unreachable_from_here`：SSH 网络握手到达但公钥/口令认证失败，未尝试或索取凭据；3389两秒检查与历史 Mac5900探测曾超时。server-node 未安装/未暴露Rex。2026-12-13重新运行 `python3 deploy/connectivity/preflight.py` 返回 `ready=false`、scope=`static_configuration_only`：操作员 `.env` 不可读，DNS/HTTPS/TURN/公网 IPv4/共享密钥与证书输入缺失；Compose 端口声明通过。没有启动部署，公网与真实 endpoint 仍 pending。
- 追加的 Windows GNU `cargo test --no-run` 已完成 RDP test source/C 编译，但最终链接因本机缺少 MinGW import libraries 未生成 exe；不会把它报告为 Windows 测试通过。当前branch 最新公开 CI 仍绑定较早提交；本次 `abc37f2` 文档提交和后续脏工作树没有对应 CI run。
- iOS暂停恢复竞态已修复并通过42项fixture、Simulator整合build、unsignedIPA打包；当前重打包IPA SHA-256为`502ab689cf57114f3b916638088426b2d44eff22cf760d85789feded60d9a14e`。App/Extension实际均unsigned；当前IPA身份只读检查和270包Rust source inventory均已重做collect/verify。签名预检仍无Development身份及匹配profiles，不是用户录屏权限问题；详细修复见 [广播实验](../mobile/ios/BROADCAST-EXPERIMENT.md)。
- 当前接手机已安装 Android SDK/ADB、Android NDK、Xcode 26.2、Swift 和 cargo；Android Controller/Agent当前 Debug APK分别为8b9681…c8e613与baa87a…9ae719，iOS unsigned IPA为502ab6…d9a14e，Mac release executable target/release/screenbridge为cd93ee…21dadd。RDP/core/client/UI最新定向release测试分别为40/123/24/20（UI另1项ignored）；移动产物身份16项、桌面产物fixture10项、release identity source15项、Rust清单25项、OpenSpec strict10项通过。当前Mac App/PKG身份检查通过，签名状态分别为ad-hoc/unsigned。Windows真实当前包与release签名未检查；PR旧分支产物身份边界见[历史检查记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/artifact-identity-followup-2026-12-13.md)。Windows MSVC target完整client check仍缺SDK/C headers，GPUI release cross-check另有shader生成限制。构建证据不能替代Windows真实endpoint互通、iOS签名安装或Android新APK实机观测。
- 已配对的实机为 iPhone 12（iOS 26.5）；当前钥匙串没有 ScreenBridge App/Extension 可用的 Apple Development 签名，故无法把 App 安装到该设备执行 ReplayKit 实测。iOS Simulator build 和启动不能替代广播生命周期或功耗验收。

- 2026-12-14 当前 ADB 只读复核：HUAWEI BKL-AL20/API29 的 Agent 仍为 `0.1.0-agent`/versionCode100，安装 APK SHA-256 `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`，MediaProjection 为 `null`，Agent MainActivity 位于前台；没有执行安装、覆盖、启动、停止或授权。Xiaomi 2107119DC serial `6491b377` 未发现 ScreenBridge Agent 包。详细结果见 [最新设备只读状态](../openspec/changes/mobile-controlled-host-assessment/android-device-readonly-status-2026-12-14-latest.md)。
- Windows 主机和受控 Mac endpoint 当前仍不可直连；接手环境需提供获准 VPN/路由或其他直接可达路径。桌面、LAN v3、ICE direct、TURN relay 和全端 CI 回归仍待执行。

2026-12-14T00:49:07Z 的无凭据探针再次确认受控Mac Screen Sharing `192.168.1.102:5900` 与Windows RDP `192.168.31.142:3389` 当前TCP超时；Rex BFS-windows的SSH认证失败且未提供或添加凭据，server-node未找到Rex。没有读RFB banner、安全协商、登录或启动桌面。结果与限制见[兼容endpoint可达性快照](../openspec/changes/compatibility-protocol-connectors/endpoint-reachability-check-2026-12-14.json)。超时不能推断服务、防火墙或系统edition原因。

随后2026-12-14T01:07:23Z 用[`probe_rfb_security_types.py`](../tools/probe_rfb_security_types.py)对同一获准Mac目标尝试一次只读RFB探测：连接超时，未收到banner、未发送版本、类型或凭据。脱敏结果见[探针记录](../openspec/changes/compatibility-protocol-connectors/apple-rfb-probe-2026-12-14.json)；这只复核网络可达性，不产生新的RFB安全类型证据。

2026-12-14T14:06Z 对已登记的受控 Mac 与 Windows 目标各复查一次：Mac 的3秒只读 RFB 探测和 Windows 的2秒无凭据 TCP 连接均超时。未收到RFB banner、未发协议版本、未发送RDP协商或凭据，没有登录、读取桌面或启动会话。[脱敏端点状态](../openspec/changes/compatibility-protocol-connectors/endpoint-reachability-readonly-followup-2026-12-14-1406z.json)只记录失败阶段和安全边界；超时不能推断远端服务或防火墙状态。

2026-12-14T19:32Z runner/签名准入复核：BFS-windows SSH 到达但公钥/凭据认证失败，server-node 非交互环境未找到 Rex；macOS Apple Development identity 为0，获准 `/Applications/ScreenBridge.app` bundle 缺失，两个profile文件未读取内容。没有远端命令、签名、安装、设备启动或录屏。具体范围见[外部准入证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/current-external-runner-prerequisites-2026-12-14-1932z.md)。

2026-12-14T19:49Z 当前本机 Android 双 ABI FFI、Controller/Agent Debug 单测各55/55（`--rerun-tasks`实际执行）、APK组装/16 KiB与source inventory检查通过；当前重建Agent SHA为`49edd70a9622e3105f9e3526448c9f5c0a9b04842ef7f3cd928a80944bc8ec8c`，与HUAWEI上只读观察到的安装SHA不同。iOS Broadcast fixture55项及Xcode Simulator unsigned build通过。没有安装设备、启动录屏/ReplayKit、签名或验证升级；详见[本机移动回归记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/mobile-local-validation-2026-12-14-1949z.md)。

2026-12-14T20:28Z Android Agent控制密码显示已默认遮罩；用户点击录屏授权后，在提交遮罩帧后清除精确匹配的自身剪贴板副本，共享态不提供密码显示/复制按钮。Controller/Agent单测各57/57通过。Xiaomi 2107119DC/API34已更新到SHA `10b473eb9e143a42fee304438584c940938a5f7e515b63c6d667be93eb27a7c0`并启动；MediaProjection与服务保持inactive。没有连接viewer或采集屏幕，记录见[凭据安全与设备复核](../openspec/changes/mobile-controlled-host-assessment/android-agent-credential-capture-safety-2026-12-14-2028z.md)。

2026-12-15 当前工作树续验：macOS release Core123、RDP connector43、UI21（1项既有 live-update 测试 ignored）、desktop viewer29项通过；release identity、desktop artifact、mobile artifact fixture 分别15/10/17项通过。当前 macOS App/PKG 元数据通过但为 ad-hoc/unsigned；Android Release APK 缺签名、iOS IPA unsigned、当前 Windows ScreenBridge PE/setup缺失。生产 preflight `ready=false`，公网及真实兼容 endpoint 未验证。细节见[当前发布准备度快照](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/release-readiness-2026-12-15.md)。

2026-12-15 Android 设备只读状态：HUAWEI BKL-AL20/API29 安装的 Agent SHA 为 `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`，与本地当前 Debug 候选不同；Agent service/MediaProjection inactive。ADB 共见两台物理设备和三台 emulator，模拟器不计作真机证据；没有安装、启动、授权或采集屏幕。详见[设备状态复核](../openspec/changes/mobile-controlled-host-assessment/android-device-readonly-status-2026-12-15.md)。

- 2026-12-13 本轮本机回归快照见 [媒体与构建验收记录](../openspec/changes/media-quality-validation/evidence/media-roadmap-2026-12-13.md)：`cargo +1.100.1 test --workspace --release --locked --offline` 为 client24、core123、internet-transport9、mobile-ffi16、RDP40、signaling10、UI20 共242项通过、1项既有UI live-update测试ignored。Python tools全套114项、connectivity最新53项、媒体 codec/report/benchmark 定向30项、OpenSpec strict10项和 `git diff --check` 已通过。Android双flavor/FFI、iOS Simulator/FFI/unsigned IPA、macOS arm64 build和产物身份检查有本机记录。dirty worktree没有对应CI run；已读取的PR run `49089358544` 绑定另一 head。local ICE direct/relay测试不能覆盖此前真实direct路径诊断，设备/公网/兼容endpoint仍分开pending。

移动能力、权限和生命周期图见 [移动被控矩阵](../openspec/changes/mobile-controlled-host-assessment/mobile-assessment-matrix-v1.md)；发布准备度与实际移动包身份见 [发布准备度](release-readiness-v1.md) 和 [移动产物检查](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/mobile-artifact-identity-2026-12-12.md)。

## 需要可用的设备与网络

1. **Windows RDP：** Windows Pro、Enterprise 或可提供 RDP host 的 Windows Server；启用 Remote Desktop 与 NLA/CredSSP，测试账户有登录权限，服务端证书可验证或能由用户在本机确认 endpoint-scoped pin。接手电脑必须能直接路由到 endpoint（可经获准 VPN）；Windows Home 不能作为入站 RDP host。不要把用户名、密码或证书私钥写入 issue、日志、仓库或聊天。
2. **macOS Screen Sharing：** 一台受控 Mac，开启系统 Screen Sharing/Remote Management，并允许使用测试账号。需要确认实际协商的 Apple 安全类型，并在不记录凭据或真实桌面内容的条件下验证认证后的 framebuffer/input 是否加密。当前 macOS UI 可由用户显式把无凭据 `vnc://` 目标交给系统 viewer；这不代表 ScreenBridge session 或安全验收。若证据拿不到，应保持系统托管/ScreenBridge 未验证安全模式的提示，嵌入式 RFB 保持关闭，不能启用 type 30 明文会话。
3. **Android：** 生命周期已在 HUAWEI BKL-AL20（Android 10/API 29）和 Android 15/API 35 模拟器验证；Android 15 模拟器还覆盖后台与 ROTATION_90。已取得真机到Mac收流、显示层提交、CPU/PSS/电量/温度的短时记录；下一步补齐实际显示帧、准确首帧/端到端延迟与持续热/功耗测量；音频能力保持 unsupported。
4. **iOS/iPadOS：** iPhone 12（iOS 26.5）与 Xcode 26.2 已可用，但须先取得可为 App 与 Broadcast Extension 签名的 Apple Development 身份，再逐项测试 picker 开始/停止、系统停止、扩展异常退出、主 App 前后台转换；只有拿到样本和 adapter 实测结果后才更新能力声明。

最新已配对HUAWEI BKL-AL20/API29与Mac的定向LAN诊断：同一IPv4子网，双向ICMP各2/2成功；使用NDK临时UDP helper与macOS随机socket，只发送固定合成bytes，双向send均成功但对端两侧均receive timeout，helper清理完成。它尚未进入ICE/PAKE/ScreenBridge或实际视频，不能外推为ISP/NAT/防火墙具体根因；详见 [LAN UDP path诊断](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/local-lan-udp-path-diagnostic-2026-12-13.md)。

真实coturn内部relay-only＋PAKE合成载荷集成已通过，包含实际双方nominated relay/SDP无direct候选、双向v3与严格错误PAKE拒绝；仅relay-only禁用不需要的mDNS修复初始化问题，direct保留默认。见 [局部集成证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-coturn-relay-pake-2026-12-13.md)。公网/跨网络设备/UI路径标签仍未验收；最新本机direct signaling回归超时已完成局部对照、根因仍未确认，不得写全量网络回归通过。

2026-12-14 Android供应链与设备验收续验：依赖锁定及严格SHA-256 verification下，controller/agent Debug单测、Debug APK assembly、Release APK assembly在离线Gradle运行中成功（187 tasks，2 executed、185 up-to-date）。Android runtime清单仍为85个组件、170个去重variant文件、1个无POM license声明；Debug与unsigned Release APK逐文件清单中8个native库均通过16 KiB ELF/ZIP对齐检查，4个独立native库哈希均精确映射至Rust target source graph或Gradle runtime AAR。真机还完成同Debug signer、同version code的原位刷新，app-private合成哨兵保持并在测后删除；未启动应用或录屏，不能算上一支持Release升级或媒体实测。Android runtime inventory测试9项、APK inventory测试11项、native mapper测试10项、tools全套136项、connectivity53项、OpenSpec strict10项与diff检查通过。Android release signer、AAR初始provenance、APK的DEX来源映射、真实媒体会话与正式升级仍pending；公网、Windows/Mac兼容endpoint门槛无变化。

## 建议执行顺序

2026-12-14T00:26Z Android runtime inventory复核：`listenablefuture:1.0`通过 `guava-parent:26.0-android` 的父POM继承Apache-2.0声明；子/父POM哈希与allowlisted Maven Central HTTPS读取一致，记录见[许可证继承证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-listenablefuture-license-inheritance-2026-12-14.json)。当前85个组件均有可解析许可证元数据，pending为0；这不是法律批准或binary provenance。上一段记录的1项无POM license是早先快照，已由[当前inventory](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-gradle-runtime-dependencies-2026-12-14.json)替代。

1. 先补齐设备/路由信息，在两个 OpenSpec change 的原任务项下记录型号、OS/edition、授权方式和测试结果。真实 endpoint 任务不要用单元测试、CI 构建或 TCP 端口可达性替代。
2. Android 2.1 已完成当前设备矩阵中的授权、显式停止、后台、旋转和系统撤权验证；继续完成 2.2 的实际显示帧、准确延迟与资源测量。Android 原型只验收视频，音频另行提案。iOS 最小视频样本到 host adapter已实现并通过整合构建，待签名可用后完成 3.1/3.2 的真机广播生命周期与媒体实测。
3. 完成 compatibility 1.1/1.2 的 Windows/macOS 安全、认证和画面/input 验收。Apple 只有全会话加密得到证据后才能考虑内嵌 connector；否则仅保留系统 viewer 路径。
4. compatibility 2.1–2.3 的共享协议、target、capability 和桌面选择 UI 已实现；继续各 connector 的帧/输入/凭据适配与错误状态集成。RDP/Apple connector 只能在真实 host 安全验收后启用；无目标端 gateway 时，ICE/TURN 必须显示 unsupported。
5. 完成兼容协议各 connector、凭据隔离、错误说明和路径边界任务；最后执行 Windows/macOS/iOS/Android CI、LAN v3/ICE direct/TURN relay 回归、OpenSpec strict 和 `git diff --check`。

接手时先检查 git status；本地尚有未提交的多项实现，不得 reset 或覆盖。只有在工作区已妥善保存且适合更新时才拉取远端。随后运行 openspec list --json 与对应 openspec instructions apply --change <name> --json。测试账号密码只在目标机系统提示或本地安全凭据流程中使用；不要复制到 Codex 会话。

历史180.802秒真机LAN观测绑定 Android Agent `3aa7cd1cefdada561f03b8aeccec2aa4d856cfc2e14b124c1d3e065ca02662d4` 与 Mac viewer `cb07354c748342a57e2fcec630b4d09db1121a71c07b52e67e93966a69433c67`；该记录不转绑到重建包。此前Android Controller/Agent Debug候选SHA分别为`8b9681d3a981982a1a3ab892af8354bef56e3ef5d017d21dee5d73c960c8e613` / `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`；2026-12-14对旧Agent候选完成同Debug签名/同version code刷新与合成app-private哨兵检查，没有启动应用或录屏。2026-12-14T06:58Z又生成当前本地Debug候选 Controller `423e821531644dfc029bcf0ace7afd34c2537dc9469eb53fa1a765fbfc669fb4`、Agent `4e20f2a21da694d692200227260c96639617805b351b8051c5789c42a189aec9`；此后没有查询设备或安装新包，因此当前安装版本未由本轮确认。历史 LAN 观测仍只绑定旧 SHA。当前 Mac release executable `target/release/screenbridge` SHA-256为`cd93ee7c487ba9a41579563bb4f37ccb18e6510c8047a2793b559d8ab221dadd`；没有新媒体运行，历史Mac观测仍绑定旧viewer cb07。最近一次已记录的iOS unsigned IPA SHA-256为`502ab689cf57114f3b916638088426b2d44eff22cf760d85789feded60d9a14e`；本轮仅构建了Simulator App/Extension，没有新IPA、Development签名或设备安装。获准授权路径 `/Applications/ScreenBridge.app` 缺失，未触发重新授权。

2026-12-15 本轮设备准入只读复核：Xiaomi 2107119DC/API34 在线，已安装 Agent base.apk 与当前 Debug 候选 SHA `10b473eb9e143a42fee304438584c940938a5f7e515b63c6d667be93eb27a7c0` 相符；MediaProjection/host service inactive，AppOp `PROJECT_MEDIA` 默认 `ignore`。Xcode 当前列出 iPhone 26.5 已配对且 booted、Developer Mode enabled，但 Developer Disk Image services unavailable、device tunnel disconnected；本机 Apple Development identity 0、provisioning profiles 0。没有安装/启动 iOS 应用、批准录屏或启动 Android/iOS 捕获。设备与本机回归边界见[本轮验证记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/screenbridge-local-validation-2026-12-15-2156z.md)。
