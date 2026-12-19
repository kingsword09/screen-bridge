# ScreenBridge 独立安全审阅包 v1

本包于 2026-12-14 整理，并于 2026-12-15 补充当前证据增量；状态仍为 **准备材料／独立审阅 pending／未审计通过**。当前 HEAD 基线为 `abc37f2123c6`，根目录有未提交及未跟踪改动，候选源码、依赖和产物尚未冻结；该短 SHA 不标识本包所述全部实现。文档日期标签不替代各证据记录的实际 UTC 时间。

本文件为 [production task 5.2](../openspec/changes/production-deployment-and-delivery-acceptance/tasks.md) 的审阅入口，不是安全保证、发布批准或风险接受。内部代码复核、多 agent 检查、单测及本地实验不构成非实现作者的独立审计。只有指定独立审阅者填写范围、发现、严重度和处置，并复核锁定候选后，才可判断该门槛是否满足；当前不得勾选 task 5.2。

## Scope

审阅依据为 production 的 [proposal](../openspec/changes/production-deployment-and-delivery-acceptance/proposal.md)、[design](../openspec/changes/production-deployment-and-delivery-acceptance/design.md)、[运维规格](../openspec/changes/production-deployment-and-delivery-acceptance/specs/self-hosted-service-operations/spec.md)、[发布规格](../openspec/changes/production-deployment-and-delivery-acceptance/specs/cross-platform-release-readiness/spec.md)，以及 [session-security 主规格](../openspec/specs/session-security/spec.md)、[公网连接规格](../openspec/changes/self-hosted-internet-connectivity/specs/internet-connectivity/spec.md)。历史 [change 内资料包](../openspec/changes/production-deployment-and-delivery-acceptance/security-review-package-v1.md) 保留旧轮次信息；其中测试数量和运维“尚未执行”等描述不能替代本包所链接的较新证据。

资产包括画面、音频、键鼠、剪贴板、文件、会话及保存的密码、邀请 bearer、TURN 短期凭据与共享密钥、TLS/平台签名私钥、配置、网络元数据和安装包来源。候选范围包括 Windows/macOS host/viewer、iOS/Android controller、Android Agent、iOS Broadcast Extension 原型、自托管 signaling/Caddy/coturn、兼容 connector 候选及构建/更新/发布链。尚未开放的候选实现也应审查其门控与未来启用条件，不能当作已交付能力。

正式审阅前须冻结 commit/tag、完整 diff、每平台架构/版本、产物 SHA-256、实际签名/entitlement、Cargo.lock 和全部生态依赖清单，并记录 CI head/run。当前材料允许先审设计与源码，但不得以该工作树的通过记录自动放行后续候选。产物与审阅版本变化时，由审阅者确定影响范围并复测。当前交付状态见 [2026-12-15 发布快照](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/release-readiness-2026-12-15.md)、[12-14历史快照](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/release-readiness-2026-12-14.md) 和 [发布记录规范](release-readiness-v1.md)。

## Threat model and trust boundaries

需要考虑同网段旁观者、主动中间人、错误密码猜测者、持有被盗邀请码者、恶意远端/畸形报文、拒绝服务来源、不可信信令或 relay、日志/备份/容器管理面读者，以及被替换的依赖或安装包。端点操作系统、用户已批准的屏幕与输入权限、明文所在进程及管理员属于本地信任边界；网络加密不防止这些端点本身被攻陷。远端知道会话密码不等于获得独立设备身份背书，邀请配对也不等于 PAKE 认证。

| 边界 | 当前可见或处理的数据 | 保护与审阅重点 |
|---|---|---|
| LAN 发现 → 未认证设备列表 | 设备名、地址、控制端口、版本、OS/显示器与链路元数据；发现默认使用控制端口加二的 UDP | 发现消息不认证设备。核对接口、广播/扫描范围、伪造响应和设备标签输入；选择设备后仍必须 PAKE。见 [discovery.rs](../crates/core/src/discovery.rs)、[README 安全状态](../README.md#安全状态)。 |
| LAN v3 host ↔ viewer | 端点持有密码和明文；网络仍可见连接地址、时序、大小、PAKE 公共消息和部分路由头 | PAKE 双向确认后才接受应用记录；TCP/文件和 UDP 认证加密。检查包界限、认证前资源、权限/功能门控、文件路径、剪贴板/隐私画面与解析器；不是匿名网络。 |
| HTTPS/WSS 客户端 ↔ Caddy ↔ signaling | Caddy 终止 TLS；signaling 看到 invite bearer、角色、SDP/candidate 和其签发的 TURN 凭据 | 管理员/反代能观察协商元数据并干扰配对；不能据此得到内层 v3 密钥。审查 WSS URL/信任根、Authorization、日志、代理内部链路、注入/拒绝服务。见 [web.rs](../crates/signaling/src/web.rs)、[部署模板](../deploy/connectivity/compose.yml)。 |
| ICE direct 对端 | 按策略交换的 host/srflx/relay candidate、SDP 和所选路径的地址 | direct 会向对端暴露其可连接地址；需根据实际 candidate/所选 pair 记录，不能承诺隐藏公网 IP。`LanOnly` 不应连接信令/STUN/TURN；`PreferRelay` 使用 relay-only policy。见 [peer.rs](../crates/internet-transport/src/peer.rs)。 |
| TURN relay/operator | 客户端和 relay 地址、allocation、时间、流量大小、TURN 用户名/认证信息 | relay 转发 DTLS 数据报，内层仍执行 v3 PAKE/AEAD；不能读画面不代表看不到元数据。TURN 用户名仍含可见到期时间，但当前签发器使用每次独立生成随机 opaque id，不再复制邀请码。同一个TURN username可关联同一分配凭据，但不能从用户名直接读取 bearer invite。当前新用户名在真实 coturn 内部 relay 和 600 秒轮换/过期流程中已复验；生产日志字段/访问仍需审阅。见 [turn.rs](../crates/signaling/src/turn.rs) 与[当前轮换记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-turn-rotation-opaque-usernames-2026-12-13.md)。 |
| 本地配置/进程/FFI | 保存的主机信息及密码、连接中的临时密码、Rust/Swift/Kotlin/C 缓冲 | 核对文件权限、备份/同步、崩溃 dump、argv/env、日志、复制及清零；系统凭据库只在明确实现的路径成立。详见下文凭据边界。 |
| 移动系统授权 → 采集服务/Extension | 系统批准后的屏幕样本、短期广播配置与凭据 | 授权/停止/撤销必须与会话状态一致；录屏不授予输入或音频能力。原型与真实设备证据分开；见移动限制。 |
| RDP/Apple 候选 → 外部协议/系统 viewer | 系统账户、远端证书、桌面/input；系统 viewer 会形成额外信任边界 | 不使用 ScreenBridge PAKE 替这些协议认证，也无 ScreenBridge ICE/TURN gateway。入口保持关闭；严格证书/NLA及 Apple 全会话保护仍有真实 endpoint 门槛。 |
| 构建/发布/更新 | 源码、依赖、runner secrets、签名、manifest 和安装包 | hash 不能自行证明来源；检查可信 CI、action/容器来源、签名血缘、升级及更新下载路径。当前有 Rust 源码依赖图、Android release runtime AAR/JAR hash/license 原始声明清单，以及 workflow action/部署镜像引用快照；均不构成冻结候选的完整 SBOM 或 provenance。 |

### 信令内存与保留的准确含义

[room.rs](../crates/signaling/src/room.rs) 使用进程内 `HashMap` 与每端最多 64 条的通道队列，不使用数据库；[默认启动参数](../crates/signaling/src/main.rs) 为最多 10,000 个房间、邀请 120 秒、单端等待 300 秒、已配对房间 3,600 秒。邀请为系统随机源的 16 字节（32 hex 字符），每进程创建邀请限制为 60 秒内 60 次。WebSocket 单消息/帧上限为 64 KiB；客户端类型只允许 offer、answer、candidate、end，不能将服务端控制类型作为客户端消息转发。

TTL 用于逻辑拒绝；新邀请会清理过期条目，join/forward 等路径检查到期，leave 删除房间。**没有定时物理清零保证，也不能声称所有内存副本到时立刻消失**。仍打开的 socket/队列引用、崩溃转储、swap、容器日志、反代访问日志、系统 journal、备份和云监控需分别审阅；“应用无数据库”不证明这些系统没有保留。服务重启会丢失应用内邀请/队列，须新邀请、新 PAKE，不能恢复旧房间。

Bearer 放在 Authorization 而非 URL query，但持有有效邀请码者可参与配对；邀请码是连接能力凭据，应使用私密渠道传递，不放入日志/报告。当前 TURN 凭据 refresh 校验房间已配对且未过期，它不证明双方已完成 ScreenBridge PAKE。审阅者需评估被盗邀请、全局限速耗尽、socket/队列/握手资源、流量放大及 TURN 滥用；已有容量/速率限制不等于公网 DDoS 防护。

## Session crypto and credentials

[secure.rs](../crates/core/src/secure.rs) 的实现为 SPAKE2-P256、显式双向确认，角色与 control/file purpose 纳入上下文；从会话输出经 HKDF-SHA256 派生 TCP/UDP、两个方向各自独立密钥。记录使用 XChaCha20-Poly1305；nonce 根据独立 key 下的 u64 sequence 构造，计数器拒绝回绕。TCP 严格序列、明文上限 1 MiB；UDP 的 8 字节可见路由头与 sequence 作为认证数据，使用 4096 包重放窗。应独立检查所用库、参数/确认、序号消耗及失败路径，而非仅依据算法名称判断安全。

连接失败、旧版、错误密码、确认失败或认证标签失败不能走 v2 明文回退。独立文件连接也有 PAKE purpose 及记录保护。公网 [SecureDataChannels](../crates/internet-transport/src/secure_channel.rs) 在已建立的 DTLS DataChannel 内继续运行 v3 PAKE 和认证记录；[tunnel](../crates/internet-transport/src/tunnel.rs) 适配已有控制/媒体通路。健康响应、SDP 配对、TURN allocation 和 DTLS 成功分别都不能代替 v3 认证及真实屏幕会话验收。

| 凭据类别 | 当前实现事实 | 不能据此作出的声明／待审问题 |
|---|---|---|
| 自动生成 host 密码 | [config.rs](../crates/core/src/config.rs) 使用 CSPRNG 16 字节，失败不生成；输出 32 hex 字符 | 128 位强度只适用于生成值。自定义检查允许 4–32 字符，不能描述为每个密码均有 128 位熵；需评估短密码与在线猜测。 |
| 保存的 ScreenBridge 主机/连接密码 | `SavedHost`、`HostConfig` 密码字段仍随 `Config::save` 进入 JSON；不实现应用层加密或系统凭据库。当前写路径使用同目录 `create_new` 临时文件，Unix 创建时 `0600` 后写入再 rename；失败时只清理本次创建的临时文件。7项合成 fixture 测试覆盖权限、symlink/collision、partial-write/rename失败及remember round-trip；`cargo +1.100.1 test --release -p screenbridge-core` 122项通过。 | 这是当前Unix文件模式和原子替换改善，不是静态加密。Windows仍依赖既有父目录ACL；各平台真实目录ACL/umask、备份、旧副本与临时文件访问仍需审阅，未读取真实配置。独立审阅者须复核代码/OS语义及残余风险。 |
| CLI 与 RDP PoC 启动密码 | [main.rs](../client/src/main.rs) 已拒绝 viewer 与 `--host` 的 `--password` argv 认证路径；直接输入统一要求 `--password-stdin`，并拒绝 TTY stdin，reader 限4096字节且错误不回显。RDP PoC 也只接受重定向非TTY stdin，限制4096字节并使用 `Zeroizing`，已移除并拒绝旧密码环境变量。viewer 仍支持读取已保存配置。 | 若旧 viewer launcher 仍把密码放在 argv，值在进程启动时已暴露给进程观察者，调用方须迁移。重定向 stdin 不保护 shell/父进程/凭据提供器/管道来源或终端历史；saved JSON 仍未加密。PoC 本机测试不构成独立安全审阅或真实 RDP endpoint 验收。 |
| 内存中的会话 key | Rust `SessionKeys` 和记录对象清理 key 缓冲，部分临时密码使用 `Zeroizing` | Swift/Kotlin 普通字符串、FFI、库内部复制及 dump 未由此证明彻底清除；不宣称物理擦除所有副本。 |
| 兼容协议凭据 | `ConnectionTarget` 不序列化账号/密码；`ProtocolCredentials` 是单次易失密码类型，RDP 候选不缓存重连凭据；RDP PoC 不再从环境变量取密码 | ScreenBridge 已保存密码路径与该模型不同。产品 RDP 账户输入/证书确认 UI 还未开放；PoC stdin 上游仍须保护凭据来源和进程外副本。 |
| iOS 广播密码 | [BroadcastSession.swift](../mobile/ios/Shared/BroadcastSession.swift) 以共享 Keychain 的 WhenUnlockedThisDeviceOnly 保存；配置只含会话/端口/时间；扩展读取后删除 | 两分钟准备期限、清理失败及合法 App Group/Keychain entitlement 需真机验证；该专用路径不代表所有 controller 保存密码都进 Keychain。 |
| TURN shared secret/凭据 | issuer 共享密钥至少 32 字节；HMAC-SHA1/Base64 为 coturn REST 兼容格式；默认凭据 600 秒；username格式为到期时间加随机opaque id，不再复制invite code | 最小长度不证明随机熵；不是使用 SHA1 加密媒体。TURN username保留可见expiry及每次随机opaque id，不再复制邀请码；日志仍包含分配元数据需防泄露；有凭据可尝试 allocation 不等于 PAKE 身份。 |

### 自定义主机密码与在线猜测

`config::check_password` 对新设自定义主机密码执行 trim 后 4–32 个 Unicode 字符、禁止控制字符的输入校验，但不检测熵、常见密码或重复密码。4 个可打印 ASCII 字符若由均匀随机源独立生成，理论空间最多约 `95^4`（26.3 bits）；界面接受人工选择，因此不能把这个上界当作实际密码强度。默认生成路径使用系统 CSPRNG 的16字节随机值（128 bits），与自定义路径应分别评价。

Windows Rust host 与 macOS Swift host 对 PAKE 失败按来源 IP 维护有界退避：首次250 ms、指数递增、上限8秒；条目闲置300秒后清理，最多4096个来源，容量满时可驱逐最旧条目。持续从单一来源尝试在达到上限后约为每小时450次；该控制不限制多个来源、不能保证代理后的来源 IP 可信，也不是公网抗拒绝服务或分布式猜测控制。代码还没有第二因素。独立审阅者需判断自定义下限、速率/容量策略和既有兼容性的风险处置；此处只描述当前实现，不构成风险接受，也未改变既有密码验证行为。

## Evidence index

下列为复查入口，状态只在各记录指定版本和拓扑内有效。本包整理期间不重跑 Cargo、设备、生产服务或密集测试；不把已有测试记录绑定到未冻结候选。正式审阅需保存自己的命令、版本与脱敏输出。

| 检查主题 | 实现/证据 | 已有证明与边界 |
|---|---|---|
| PAKE、方向/用途/会话 key 隔离 | [secure.rs 测试](../crates/core/src/secure.rs)、[历史安全任务](../openspec/changes/archive/2026-12-10-secure-lan-session-transport/tasks.md) | 包含匹配/错密码、畸形 share、control/file purpose；不是独立密码分析或所有平台实机互通。 |
| 篡改、重放、序号边界和在线节流 | 同上；TCP AEAD、UDP 路由头认证、跨方向/跨会话拒绝、4096 包窗口与 wrap 拒绝；AuthThrottle 有界 4096 来源、300 秒 TTL、250ms 起最大 8 秒退避 | 按源 IP 的新握手退避不证明分布式来源、代理后真实 IP 或公网抗拒绝服务。 |
| 无明文降级/安全后续流量 | [net.rs](../crates/core/src/net.rs) 的 `connect_rejects_a_legacy_plaintext_host_without_fallback`、`connect_keeps_followup_tcp_and_udp_traffic_authenticated`；[移动 FFI](../crates/mobile-ffi/src/lib.rs)、[Mac Control](../host/Sources/ScreenBridgeMac/Control.swift)、[SelfTest](../host/Sources/ScreenBridgeMac/SelfTest.swift) | 代码/回环检查不替代每个平台组合的真实握手和凭据生命周期；Mac self-test 中跳过/失败的运行不能当通过。 |
| 邀请/协商最小化、失效、队列和服务恢复 | [room.rs](../crates/signaling/src/room.rs)、[web.rs](../crates/signaling/src/web.rs)、[本地重启记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/local-recovery-2026-12-12.md) | 本地真实服务重启/重建后旧房间与邀请拒绝、新邀请可用；无生产主机恢复或跨网络 PAKE 证明。 |
| 本机与真实LAN direct path局部诊断 | [本机direct candidate对照](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/local-direct-path-diagnostic-2026-12-13.md)、[HUAWEI→Mac定向UDP](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/local-lan-udp-path-diagnostic-2026-12-13.md) | loopback ICE、合成control echo通过；非loopback本机wildcard未完成selected pair；真实同子网ICMP双向通过而合成UDP send后对端均超时。不是ScreenBridge ICE/PAKE运行或失败根因证明，权限/TCC/NAT/firewall细因保持未定。 |
| ICE 与中继上的 v3 保护 | [transport 源码](../crates/internet-transport/src/secure_channel.rs)、[peer 路径/候选](../crates/internet-transport/src/peer.rs)、[本地 relay 探针源码](../crates/internet-transport/examples/coturn_relay_probe.rs) | 本地/工具范围与真实公网 gate 分开。[真实coturn内部集成](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-coturn-relay-pake-2026-12-13.md) 已验证actual selected relay、四份SDP无direct候选、双向v3/合成负载与typed错误PAKE拒绝，资源清理完成；不替代公网/真机/UI/性能，内部direct signaling回归超时另行诊断。 |
| TURN 密钥轮换、半同步和到期拒绝 | [当前随机opaque username轮换记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-turn-rotation-opaque-usernames-2026-12-13.md)、[JSON](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-turn-rotation-opaque-usernames-2026-12-13.json)；此前[旧格式证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-turn-rotation-2026-12-13.md)保留历史范围。 | 当前 Rust signaling 为 host/viewer 分别签发 opaque 凭据；真实 coturn 双端 allocation、半同步拒绝、回滚及600秒到期后拒绝/重新配对通过。仅为本机隔离部署，不证明公网、生产 secret manager、peer permission、ChannelBind、nominated relay 或 PAKE。 |
| 证书更新/回滚/临近到期 | [真实隔离证书记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-certificate-rotation-2026-12-13.md)、[JSON](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-certificate-rotation-2026-12-13.json) | Caddy/coturn/Rust signaling，正常链/SAN/有效期、old→new→rollback、WSS 及 TURNS Allocate；不证明 ACME 自动续期、生产域名、外部告警投递或 ICE/PAKE。3.3 未完成。 |
| RDP 本地安全/资源边界 | [connector 修复记录](../openspec/changes/compatibility-protocol-connectors/local-boundary-validation-2026-12-13.md)、[RDP 源码](../crates/rdp-connector/src/lib.rs) | endpoint 专属 pin、禁 ambient TLS keylog、认证前不发真实用户名 cookie、取消/超时、有界 framebuffer/input 等本地检查；没有真实 RDP endpoint 通过。 |
| Apple RFB 无凭据安全类型探针 | [探针源码](../tools/probe_rfb_security_types.py)、[6项fixture tests](../tools/test_probe_rfb_security_types.py)、[当前Mac probe结果](../openspec/changes/compatibility-protocol-connectors/apple-rfb-probe-2026-12-14.json) | 假RFB fixture验证协议版本与安全类型解析、不会选择类型/发送凭据；当前真实Mac目标不可达、未收到banner。fixture不代表真实Apple服务类型或载荷加密。 |
| 平台身份/manifest | [发布规范](release-readiness-v1.md)、[实际移动产物检查](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/mobile-artifact-identity-2026-12-12.md)、[最新快照](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/release-readiness-2026-12-13.md)、[manifest 工具](../tools/release_artifacts.py) | 生成/hash 检查与实际信任签名、受支持升级分别验收；旧证据保持原产物绑定，不能验收后续重建。 |

## Operations and metadata review

操作入口分别见 [部署与预检](../deploy/connectivity/README.md)、[重启恢复](../deploy/connectivity/RECOVERY.md)、[TURN 轮换/回滚](../deploy/connectivity/TURN-ROTATION.md)、[TLS 证书续期/告警](../deploy/connectivity/CERTIFICATES.md)。公网需操作员主机/DNS、正常可信证书、外部 IPv4 与 TCP/UDP 防火墙；静态预检、health、WSS、STUN、TURN Allocate、ICE 所选 pair、v3 PAKE 和媒体功能必须分别记结果。当前静态检查见[初始 production preflight](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/current-production-preflight-2026-12-13.json)与[阈值语义跟进](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/current-production-preflight-followup-2026-12-13.json)：本地配置未就绪，Compose端口声明通过，但外部网络/会话均未检查；跟进输出明确证书窗口 pass 仅验证参数范围。报告不含秘密，也不代表生产部署测试。

当前 production [Compose](../deploy/connectivity/compose.yml) 把 shared secret 注入 signaling 环境及 coturn 命令参数；具容器 inspect/管理、宿主进程读取权限的主体可接触秘密。模板 coturn 使用 stdout 日志；新签发器的 TURN 用户名含到期时间与随机opaque id，不再直接复制邀请码。最新隔离实测已证明当前 host/viewer 独立签发的凭据可被 coturn 接受，半同步、回滚及默认600秒到期行为通过，见[当前轮换记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-turn-rotation-opaque-usernames-2026-12-13.md)。仍要核对生产日志级别、字段、导出/保留、秘密管理面及访问权限；不能声称“未提交 `.env`”即完成秘密保护。轮换手册明确禁止输出展开的 Compose config/inspect/启动参数。隔离实验使用临时0700/0600文件、受限挂载且不在容器创建参数/env或日志输出秘密，**该实验的隔离措施不能推导为production模板已全部采用**。

操作员应在独立审阅中提交脱敏的代理与服务日志字段样本、保留/删除/备份策略、崩溃和 core dump 策略、秘密管理面与最小权限、轮换中断/回滚路径和外部告警送达证据。真实值、TLS/签名私钥、邀请码、TURN 用户名/密码、账户、地址、桌面帧、raw SDP/candidate 不进入本仓库或常规 CI artifact。公开产品 ID、产物 hash、可信签名指纹可按用途记录；需要真实拓扑/凭据的复现材料由操作员私密保管。

## Dependencies, licensing and provenance

[依赖清单说明](dependency-inventory.md) 与 [七组 Rust target 采集记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rust-source-inventory-2026-12-13.md) 提供 SPDX 2.3 JSON + scope sidecar 的生成/复验入口。范围是给定 Cargo root/target 的 resolved normal/build 源码图，排除 dev-only，标注 build/proc-macro 的 host 编译域；workspace feature 统一可能过近似。registry checksum 标识源码 crate archive，不是二进制。`partial=true`、`binary_composition_verified=false` 必须保留。

Android增补了[controller/agent release runtime Gradle inventory](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-gradle-runtime-dependencies-2026-12-14.json)：85个唯一组件、每变体85个去重AAR/JAR文件；84个组件在其POM中直接声明许可证，`listenablefuture:1.0`通过 `guava-parent:26.0-android` 的Apache-2.0 POM声明继承许可证，子/父POM哈希与allowlisted Maven Central HTTPS读取的字节一致，见[继承证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-listenablefuture-license-inheritance-2026-12-14.json)。父POM继承只解析供应商声明元数据，不是法律批准，也不能证明AAR/JAR下载来源。24份POM是固定Google Maven/Maven Central HTTPS只读补查。app/settings lockfiles已生成；Gradle verification metadata有478个组件、728个SHA-256条目（`verify-metadata=true`、`verify-signatures=false`）。初始哈希来自当时Gradle cache，不带上游签名。

2026-12-14 controller/agent Debug单测/APK与unsigned Release APK assemble在严格离线验证下成功。APK内容清单逐项哈希包内文件并检查native ELF及ZIP数据16 KiB对齐；[native source binding report](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-native-source-bindings-2026-12-14.json)将两个ABI的`libscreenbridge_mobile.so`精确绑定到各278包Cargo target source inventory，并把`libandroidx.graphics.path.so`绑定到Gradle runtime AAR `androidx.graphics:graphics-path:1.1.0`的同字节成员。新增[DEX类名归属报告](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-dex-class-attribution-2026-12-14.md)对四种APK中的DEX descriptor与SHA-256核验过的Gradle AAR/JAR以及Kotlin/Javac编译输出类名匹配；每份覆盖约17,000个类，其中12,032个唯一匹配至63个Gradle组件，另有Controller 200、Agent 203个匹配到项目编译输出，约4,800–5,600个仍未归属。runtime inventory测试12项、APK content测试11项、native mapper测试10项、DEX mapper测试11项。

这些证据仍不是完整APK SBOM：DEX匹配只按类名而非字节码/源码；约5,000类未归属。Rust源图保持partial，AAR cache初始provenance未经验证，也未验证签名血缘或license批准。Android SDK/framework、Gradle plugin/buildscript、CI actions和容器仍未完整覆盖；漏洞审核及非作者独立安全审阅仍待完成。

新增的 [CI action 与部署镜像引用清单](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/ci-supply-chain-reference-inventory-2026-12-14.json) 对当前3份 GitHub workflow 记录25次 action 使用、6个 action 仓库/ref，并按每个固定 commit SHA 读取并哈希公开 `LICENSE` 字节；同时记录 connectivity Dockerfile/Compose 的4个镜像引用。当前 action ref 和4个镜像均已固定到公开 registry 的不可变引用，镜像 digest 的采集时间与端点见[manifest digest 记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/container-manifest-digests-2026-12-14.md)。三个 workflow checkout 后的 `--require-immutable` 门禁会拒绝任何未来回退到可变 action/image tag。LICENSE 文件没有可自动识别的 SPDX identifier，清单保留 `NOASSERTION` 且 `approved=false`。`--verify-report` 可复核生成器与当前源文件/引用匹配，但不证明报告签名或上游来源。它不检查 action 源码/依赖、容器镜像层、镜像许可证或漏洞；镜像层 provenance、许可证处置及独立审阅仍需基于冻结候选复核。

固定的 `gradle/actions/setup-gradle` action 根 LICENSE 说明该仓库主要为 MIT，但包含另行限制许可的 proprietary `gradle-actions-caching` 组件。Android workflow 已移除该 action，改由固定 commit 的 `actions/setup-java` 使用其 Gradle `cache: gradle` / GitHub Actions cache 支持；供应链 inventory 对残留 `gradle/actions/setup-gradle` 引用 fail-closed 拒绝。之前的 `cache-provider: basic` 观察与该 action 的上游许可证文本已保留为[历史快照](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/gradle-action-cache-license-scope-2026-12-14.md)，最终 workflow 和替代缓存的固定源码哈希见[action 移除记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/gradle-action-cache-action-removal-2026-12-14.md)。移除不构成对历史使用范围的法律批准，也不覆盖其他 action、镜像、SDK 与完整构建链；独立安全/许可审阅继续 pending。

对固定的 `actions/setup-java` commit 已重新核对其 public `LICENSE` 字节，首行写明 MIT License，SHA-256 与 action/镜像 inventory 完全匹配；因为没有 SPDX identifier，自动报告继续是 `NOASSERTION`/`approved=false`。观察与限制见[固定 LICENSE 证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/setup-java-pinned-license-observation-2026-12-14.md)。这不覆盖它的依赖包、runner 镜像或完整二进制来源，也不构成法律批准；需要非作者审阅。

新增的 [RustSec 锁文件扫描](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rustsec-lockfile-audit-2026-12-14.md) 绑定当前 Cargo.lock SHA 与 RustSec 数据库 commit；隔离安装的 cargo-audit 0.23.0 对1093个锁定依赖发现1条 vulnerability、10条 unmaintained、9条 unsound，0个 yanked。`serde_json` 已从1.0.154更新至1.0.157，当前扫描不再报其3条 2026 advisory；serde 家族从 yanked 的1.0.229更新至1.0.230。剩余 RSA Marvin advisory 在 `ironrdp-connector 0.12.0 → picky 7.0.0-rc.26 / sspi 0.23.0 / winscard 0.4.0 → rsa 0.10.0-rc.18` 路径；Cargo 拒绝仅升级 RSA，因为上游存在精确 prerelease 约束。该路径属于未接入 desktop 产品的 RDP candidate crate；当前 UI 产品门保持关闭，但正式启用前必须升级兼容依赖并重跑安全审阅。没有对 advisory 做 ignore。10条维护状态与9条 unsound 信息也未抑制，须按 target/feature/path 复核；锁文件扫描不证明所有依赖都进入发行二进制，非作者独立审阅仍 pending。

已追加 [RSA 上游兼容性复核](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rdp-rsa-upstream-constraints-2026-12-14.md)：目前稳定 RSA 修复版虽已发布，IronRDP connector 的 Picky 精确 pin 仍阻止安全组合进入 lock graph。另将全部19条 unmaintained/unsound finding 以 `cargo tree --target all` 反向路径归为8个 UI/client dependency graph package/version 与3个仅属 RDP candidate graph 的 package/version，见[逐项报告](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rustsec-maintenance-soundness-paths-2026-12-14.md)。这些是依赖图定位，不是最终二进制组成、运行时可达性或严重度/接受决定；所有 finding 均未 suppression，待独立审阅者复核冻结候选并填写 disposition。

随后 crates.io 发布 `ironrdp-connector 0.13.0`，它改用 `picky rc.31`、`sspi 0.24` 和稳定 `rsa ^0.10`；但临时升级组合在 release 编译时暴露 connector 与声明的 `ironrdp-pdu 0.11.0` API 不匹配（缺少 `rdstls`/`orders`）。因此该版本没有进入 Cargo.lock，RSA advisory 仍保持未 suppression；[完整兼容性证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rdp-rsa-ironrdp-013-compatibility-2026-12-14.md)记录 API/下载哈希、失败边界与恢复后的锁图。这个失败进一步证明 RDP gate 不能仅凭“修复版本已发布”开放，仍须同步 PDU 的上游 release 或独立审阅 fork，再进行目标构建和真实 endpoint 验收。

随后确认首次失败的锁图当时停留在 PDU 0.11.0；crates.io 的 `ironrdp-pdu 0.11.1` 导出缺失 API。ScreenBridge 当前 dirty RDP candidate 已更新为 IronRDP 0.13.0 配套版本，cargo-audit 0.23.0 对新锁文件的扫描为 **0 vulnerability**、10条 unmaintained、9条 unsound、无 suppression；锁图中的 `rsa` 已是0.10.0。release connector 43项、release check、Windows GNU `cargo check --tests` 和 macOS/Windows GNU source-inventory integrity verification 均通过。证据、API/crate/lock/source 哈希及能力范围见[更新验证记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rdp-ironrdp-013-rsa-fix-validation-2026-12-14.md)。这消除了当前 candidate lock graph 中的 RSA advisory，但 RDP 入口仍因真实 Windows endpoint、原生 Windows runtime、独立安全审阅及最终发布二进制组成未验而关闭。

2026-12-15 在相同 `Cargo.lock` SHA 上用临时安装的 cargo-audit 0.23.0 再次 fresh 扫描，仍为1099个依赖、0 vulnerability、10条 unmaintained、9条 unsound、0 yanked、无 suppression；lock 与 raw JSON SHA 绑定见[复扫记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rustsec-lockfile-audit-followup-2026-12-15.md)。这项复查确认当前依赖图未出现新 advisory；最终发行物 SBOM、target/feature findings 处置和非作者审阅仍待完成。

已采集清单在本地 dist，非签名发布资产；记录有 Cargo.lock/metadata/SPDX 及可选产物 hash 绑定，Windows 图无实际 installer/EXE 绑定。采集与后续源码/lock/产物会继续变化，冻结后须重新采集、关联与 verify，不能只复制历史包数或 hash。RDP 独立依赖解析/宽松许可证选项检查不能代替 desktop 实际打包图，也不表示许可证批准。当前 desktop 不因 workspace 中有 RDP PoC 就自动包含全部 PoC 依赖。

全生态与供应链缺口包括 Android framework、未纳入runtime artifact清单的Gradle plugin/buildscript provenance、Apple SDK/framework/Swift 与系统运行时、Windows SDK/DLL/driver、构建脚本下载、CI actions、容器镜像和 OS 包、installer/update 下载链及最终二进制组成。还需确认artifact provenance、审阅许可证全文与 notices、处理无声明许可、漏洞检查和复核修复；Maven license 名称或 SPDX 标识可解析不构成全产品法律/安全结论。AV1/ProRes 未加入运行时或发行依赖，[本机 FFmpeg 离屏实验](../openspec/changes/media-quality-validation/evidence/m2-codec-offline-2026-12-13.md) 不把测试机 FFmpeg 组件变成 ScreenBridge 包内容。

## Known limitations and open review decisions

| 范围 | 准确状态与仍需验证内容 |
|---|---|
| Android Agent | 独立 flavor、逐次 MediaProjection 系统同意、可见前台服务/通知、停止与撤权释放，不在进程重建后自动录屏。当前是仅观看：无 RECORD_AUDIO/Accessibility，音频/输入/剪贴板/文件关闭。[权限说明](../mobile/android/AGENT-PERMISSIONS.md)、[当前产物 LAN 观测](../openspec/changes/mobile-controlled-host-assessment/android-current-native-observation-2026-12-13.md) 只证明指定设备/产物；模拟器撤权不能当全部厂商真机覆盖，物理呈现/e2e/功耗未测。 |
| iOS Broadcast | Extension 在 ReplayKit 系统开始后才编码/监听；配置不启动录屏；无音频/输入/文件/剪贴板。共享 Keychain/App Group、签名和真实 picker/后台/锁屏/异常退出/v3 收流仍待真机。[广播说明](../mobile/ios/BROADCAST-EXPERIMENT.md) 的 42 项合成 fixture、Simulator 和 unsigned IPA 不证明授权 entitlement 已可分发。 |
| RDP | IronRDP low-level 独立候选，要求 CredSSP/NLA、严格 TLS 或目标专属明确 pin；拒绝 Standard RDP/legacy TLS-only，不开放产品连接/UI。真实 Windows Pro/Server 认证、证书、首帧/input/断开仍 pending；Home 不提供系统入站 host。无 ScreenBridge ICE/TURN gateway。 |
| Apple Screen Sharing | RFB type 30 不能因认证保护就声称后续 framebuffer/input 加密；33/35/36 的完整会话保护未验收，不自动降级 VNCAuth。系统 `vnc://` 目前是无凭据 URL/交接状态纯候选，不能将外部 app 被接收等同已认证。产品 launcher/内嵌入口关闭，HPS 与普通 RFB 独立且不承诺 Windows 支持。见 [选择记录](compatibility-protocol-selection.md)、[指南](compatibility-connection-guide.md)。 |
| 公网和运维 | 本地隔离轮换/证书/协议实验不是两个真实外部网络的 production direct/relay 验收。真实 DNS/ACME、外部告警、主机恢复、新邀请/PAKE与 selected candidate 一致性仍有门槛。 |
| 发布与身份 | 本地 Android Debug、Mac adhoc/链接签名、iOS unsigned 与受支持 release signer 不同；无签名/元数据源码不能证明原位升级和系统授权保留。当前工作树未冻结，历史 CI 不能验收当前代码。 |

以下是本次资料整理发现、尚待独立审阅处置的事实：保存密码仍以JSON存储且各平台ACL/备份边界未审，Unix临时文件权限已加强但不等于静态加密；自定义短密码与在线猜测；viewer/host CLI 已拒绝消费 argv 密码并仅接受重定向非TTY stdin，但旧调用方若仍传 `--password`，值在启动时仍暴露给进程观察者，须完成调用方迁移；RDP PoC 已拒绝密码环境变量并改用有界非TTY stdin，但上游凭据来源、管道和进程外副本仍待审阅；production模板shared secret的command/env管理面与日志可见性；TURN username曾明文带邀请码，现已改为随机opaque id，并通过真实coturn内部relay及600秒轮换/过期复验。生产日志字段/访问、production secret管理、信令TTL物理清理与基础设施保留仍待审阅。严重度和是否接受由独立审阅者依据威胁场景判断，本包不代填。任何已知限制都不因代码修复或写入本包而自动获得风险接受。

## 2026-12-15 evidence delta

本节只更新证据索引，不冻结或批准候选，也不替代独立审阅者填写下方记录模板。

| 审阅主题 | 当前证据 | 状态边界 |
|---|---|---|
| 当前代码回归 | macOS release 测试：Core123、RDP connector43、UI21（1项既有 live-update 测试 ignored）、desktop viewer29项通过；identity/artifact fixture 42项通过；OpenSpec strict10/10、`git diff --check`通过。 | 工作树 dirty、HEAD `abc37f2`，不是冻结 release 或远端 CI。Windows 原生测试未运行；交叉编译不能作 Windows runtime 结论。 |
| 实际产物身份 | [当前本地产物复核](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/current-local-artifact-identity-2026-12-14-1905z.md)：macOS App/PKG metadata通过但为 ad-hoc/unsigned；Android Debug双flavor仅验证Debug signer，Release APK缺签名；iOS IPA unsigned且无provisioning profile；当前Windows ScreenBridge PE/setup缺失。 | 不是 release signer lineage、签名信任、安装升级或最终二进制 provenance 的通过证据。 |
| Android Agent 设备边界 | [2026-12-15只读快照](../openspec/changes/mobile-controlled-host-assessment/android-device-readonly-status-2026-12-15.md)：BKL-AL20上安装的旧Debug APK SHA与当前候选不同，Agent service/MediaProjection inactive。 | 本轮未安装/启动或采集屏幕。新实机媒体实验仍需设备用户在 Agent 与系统 MediaProjection 对话框明确确认；旧哈希测量不能转绑新包。 |
| 公网与独立审阅 | [当前发布快照](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/release-readiness-2026-12-15.md)：preflight `ready=false`、外部 DNS/WSS/TURN/ICE=`not_checked`；review record template仍全部 pending。 | 无生产主机/DNS/证书/secret及不同网络 peers；没有非本实现作者审阅者、发现级别或风险处置。 |
| Cargo 依赖扫描 | [2026-12-15 RustSec复扫](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rustsec-lockfile-audit-followup-2026-12-15.md)：1099依赖、0 vulnerability、10条 unmaintained、9条 unsound、0 yanked、无 suppression。 | 绑定当前锁文件，不是最终产物 SBOM；target/feature reachability、警告处置、传递依赖来源和许可证仍须独立复核。 |
| Android Agent 凭据呈现 | [凭据安全与设备复核](../openspec/changes/mobile-controlled-host-assessment/android-agent-credential-capture-safety-2026-12-14-2028z.md)：屏幕默认遮罩 credential；投屏启动前提交遮罩帧并在剪贴板精确匹配时清除自身密码；共享态隐藏显示/复制控件。双flavor Android tests各57项通过，Xiaomi API34 Debug包安装并启动。 | 这只减少Agent自屏幕采集时对当前连接密码的明文暴露面；ClipData/System UI、用户主动显示、跨设备剪贴板、安全输入渠道和媒体/网络链路仍需审阅。未发生MediaProjection授权或viewer连接；不是独立安全结论或风险接受。 |

报告内 2026-12-14 较早的 IronRDP 0.12 / RSA advisory 段落是当时依赖状态的历史记录；后续已切换到配套 IronRDP 0.13/PDU 0.11.1，当前锁文件与复扫应以[稳定 RSA 更新证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rdp-ironrdp-013-rsa-fix-validation-2026-12-14.md)和上述 RustSec follow-up 为准。该修复没有消除真实 Windows endpoint、原生 Windows 运行时、兼容协议全路径或独立审阅门槛。

## Independent review record template

以下表格由非本实现作者的审阅者填写。准备者/内部 agent 不代签；未完成字段保持 `pending`。受控复现可另存私密附件，公开记录只放脱敏引用。

| 审阅字段 | 待填写值 |
|---|---|
| 审阅者、角色/资质、联系方式的私密记录 | pending |
| 与实现的独立性、利益冲突及限制 | pending |
| 审阅起止 UTC、方法/工具版本 | pending |
| 冻结 commit/tag、完整 diff/lock hash；是否 clean | pending；当前未冻结/dirty |
| 各平台/变体/架构、实际 artifact hash、签名/CI run | pending |
| 纳入范围、信任假设、攻击者能力、明确排除项及影响 | pending |
| 源码/协议/运行测试分别覆盖内容与未执行项 | pending |
| 发现总览、未关闭项、复测版本与证据 | pending |
| 最终 disposition、发布支持限制、后续触发重审条件 | **pending；未审计通过** |

每个发现复制一份记录：

| 发现字段 | 待填写值 |
|---|---|
| ID、标题、组件/源码位置、受影响候选 | pending |
| 前提、可复现步骤、期望/实际行为、脱敏证据 | pending |
| 受损资产/跨越边界、可利用性和影响 | pending |
| 严重度及依据（含评分版本/向量，如使用） | pending；允许 critical/high/medium/low/info/待定，须解释 |
| 建议修复、负责人、计划期限 | pending |
| 处置（修复/接受/延期/不适用）与理由 | pending |
| 风险接受人/权限、范围、到期日和补偿控制 | pending；无具名决定不得视为已接受 |
| 修复 commit、受影响产物、复测人/日期/结果 | pending |
| 残余风险、发布阻断/条件、关闭批准 | pending |

独立审阅者应至少追踪本包全部待处置事实，并检查加密/错误与降级、FFI 和不可信输入、发现与 candidate/IP、邀请/日志/保留、TURN 滥用与轮换、TLS/密钥/签名、依赖来源和更新链、移动授权及兼容入口门控。测试通过和报告生成不能代替发现关闭、风险接受或明确支持范围决定。

2026-12-14T13:06Z 已将 RustSec advisory DB 更新到当前 `main` 并用同一 Cargo.lock 重扫；1条 RSA vulnerability、10条 unmaintained、9条 unsound、0 yanked，与12-11 snapshot的lockfile findings计数/ID相同。当前工具、数据库、锁文件和原始JSON哈希见[复扫记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rustsec-current-db-followup-2026-12-14.md)。该 freshness check 不证明最终 binary composition，也不构成独立审计或风险 disposition。
