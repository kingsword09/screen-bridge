# ScreenBridge 独立安全审阅资料包 v1.0

状态：**资料已整理；独立安全审阅 pending；未审计通过。**

资料基于当前工作树检查，生成日期为 2026-12-12。执行正式审阅前，审阅者应锁定并记录被审阅的 commit/tag、平台构建和依赖清单；本文件引用的源码会继续变化，当前工作树中的测试通过不等于所引用版本已发布。

## 审阅范围与信任边界

ScreenBridge 的受保护资产包括被控桌面画面、键鼠输入、剪贴板、文件、音频、会话凭据、TURN 共享密钥、一次性邀请与网络协商元数据。范围包括 Windows/macOS 主机和 viewer、iOS/Android 控制端与 Android Agent 原型、LAN v3 会话、自托管 signaling/Caddy/coturn 部署及当前 release workflow。

安全边界按组件区分：

| 组件/路径 | 可见数据与信任责任 | 当前依据及审阅重点 |
|---|---|---|
| ScreenBridge host 与 viewer | 端点负责保护本机、会话密码和明文桌面/输入；v3 先做 PAKE 双向确认，再分别加密控制/文件 TCP 与媒体/控制 UDP。`SessionKeys` 使用 `ZeroizeOnDrop`；流量 sealer/opener 也在 drop 时清零自身 key buffer。 | [session-security 主规格](../../../openspec/specs/session-security/spec.md)、[secure.rs](../../../crates/core/src/secure.rs)、[net.rs](../../../crates/core/src/net.rs)。检查随机数、SPAKE2 参数/角色确认、密钥用途隔离、AEAD nonce/序号、重放窗、清零生命周期和跨平台实现一致性。 |
| ScreenBridge LAN discovery | 同一网络上的发现者可获知 host 名称、控制端口、OS/显示器元数据与 LAN 地址；发现不是认证，也不会取代 PAKE。用户应把本地网络和所连接的其他设备视为可观察范围。 | [discovery.rs](../../../crates/core/src/discovery.rs)、[README 安全说明](../../../README.md)。验证广播的字段、接口范围、用户关闭发现后的行为及 UI/IP 暴露告知。 |
| signaling + WSS | signaling 收到一次性 invite bearer 和 SDP/ICE negotiation；TLS 由 operator 管理的 Caddy 终止。服务将配对/候选队列保存在进程内存，不承担 ScreenBridge 屏幕会话密钥或媒体载荷转发。Operator、宿主机 root 和 TLS 终止代理属于可信管理边界。 | [signaling room.rs](../../../crates/signaling/src/room.rs)、[web.rs](../../../crates/signaling/src/web.rs)、[README 运维说明](../../../deploy/connectivity/README.md)。审查 bearer/redaction、代理访问日志、备份、进程崩溃、拒绝服务、TLS 密钥和实际保留行为。 |
| ICE direct / coturn relay | 客户端交换 candidate，并根据 nominated candidate 判断 direct/relay。TURN 可见 allocation 身份、网络地址、时序和流量大小；WebRTC DataChannel 的 DTLS 与内层 ScreenBridge v3 会话保护数据内容。relay operator 仍属于网络元数据信任边界。 | [peer.rs](../../../crates/internet-transport/src/peer.rs)、[secure_channel.rs](../../../crates/internet-transport/src/secure_channel.rs)、[tunnel.rs](../../../crates/internet-transport/src/tunnel.rs)、[turn.rs](../../../crates/signaling/src/turn.rs)。检查真实 TURN-only candidate、relay 不解密、凭证过期和密钥轮换。 |
| RDP / Apple Screen Sharing | 当前兼容协议入口保持禁用，尚无已启用的 ScreenBridge RDP/Apple connector 会话。未来 connector 将接触对应系统账号凭据、远端桌面及服务端身份。 | [兼容协议选择记录](../../../docs/compatibility-protocol-selection.md)、[handoff](../../../docs/handoff-device-validation.md)。endpoint 安全模式和真实互通尚未验收；不能把 PoC 单测当作 connector 产品审计。 |
| 移动被控 | Android Agent 依用户逐次授权的 MediaProjection 分享视频；当前触控、通用键盘及音频能力未开放。iOS ReplayKit 的真机签名/广播链路仍待验收。 | [Android 权限说明](../../../mobile/android/AGENT-PERMISSIONS.md)、[移动验收 handoff](../../../docs/handoff-device-validation.md)。检查投屏同意、停止/撤权、通知、日志/指标隐私和发行限制。 |

## 已有控制与可复查证据

以下是当前实现/测试证据，证明范围限于测试覆盖项，不构成第三方安全意见：

| 控制 | 可复查证据 | 当前验证记录 |
|---|---|---|
| PAKE 双向密钥确认；错密码、畸形 share 拒绝 | `secure.rs` 测试 `matching_password_confirms_both_peers_and_derives_directional_keys`、`wrong_password_fails_confirmation`、`malformed_pake_share_is_rejected_before_session_setup`。 | `cargo +1.100.1 test --release -p screenbridge-core`：106 passed，0 failed（2026-12-12 当前工作树）。这验证软件逻辑，不验证端点被攻陷、密码强度策略适配或外部密码分析。 |
| TCP/UDP 认证加密、方向与会话隔离、篡改/重放拒绝 | `secure.rs`：TCP AEAD、错方向/跨会话密钥、UDP 路由头认证、4096 包 replay window、错误方向/会话与重复/过期包测试。 | 同上；另有 `net.rs::connect_rejects_a_legacy_plaintext_host_without_fallback` 覆盖新客户端拒绝旧明文 host。 |
| 在线认证节流 | `secure.rs::auth_throttle_escalates_caps_expires_bounds_and_resets`；host 入口在新握手时按 peer IP 查询有界退避表。 | Core 测试通过。分布式来源、代理后的地址可信度与公网 DDoS 仍不由该测试证明。 |
| signaling 邀请、过期/消耗、速率及容量限制 | [room.rs](../../../crates/signaling/src/room.rs)：16-byte CSPRNG invite（32 hex chars）、默认 120 s invite TTL、单进程内存 `HashMap`、60 s 邀请速率窗、房间数上限和 wait/session TTL。`web.rs` 的测试覆盖健康端点、invite、配对和 negotiation relay。 | `cargo +1.100.1 test --release -p screenbridge-signaling`：9 passed，0 failed（2026-12-12 当前工作树）。默认时长和限额应在正式服务配置审阅时复核。 |
| signaling 的数据最小化 | signaling 类型只接受 offer/answer/ICE candidate/end；无接口传输 PAKE 会话密钥或屏幕 payload。TURN 凭证使用共享 secret 的 HMAC-SHA1 兼容 coturn REST auth 格式，默认有效期 600 s。 | 测试确认过期 invite 拒绝、仅转发协商消息、TURN 凭证设置过期时间且 `Debug` 不输出共享密钥。仍需检查 Caddy/coturn/宿主日志、内存 dump、监控及 operator 管理面。 |
| TURN 与发布私密输入隔离 | [静态 preflight](../../../deploy/connectivity/preflight.py) 只读取 `.env` 数据且输出检查 ID/通用原因；[`.gitignore`](../../../.gitignore) 忽略 `deploy/connectivity/.env` 和 `certs/`。 | `python3 -m unittest discover -s deploy/connectivity -p 'test_*.py' -v`：5 passed；fixture 覆盖缺失/错误/通过、证书 SAN/有效期、私钥匹配、Compose/端口错误与输出脱敏。真实 operator config 和证书未配置；preflight 没有验证公网。 |
| TURN/ICE payload 保密与路径报告 | WebRTC `SecureDataChannels` 在建立 DataChannel 后另行完成 v3 PAKE；data channel 内控制/媒体仍使用 v3 加密记录。`PeerSession::selected_path` 检查实际 selected candidate 类型。 | 有本地 direct/relay protocol tests；必须以真实公网 direct 和 relay-only 结果复核 nominated path 与 UI 一致性，当前状态 pending。 |

既有安全 change 的逐项历史记录见[归档任务](../../../openspec/changes/archive/2026-12-10-secure-lan-session-transport/tasks.md)。其中 CI/loopback 测试不能代替独立密码学审阅、真实公网验证或发布产物 SBOM。

## 暴露面、运维和限制

- **发现与 IP：** LAN discovery 会让同网络设备看到 host name 与地址；公网 ICE host/srflx candidate、TURN allocation 与 signaling 服务可能暴露公网/映射地址、区域/网络元数据和连接时间。具体 candidate 暴露应按网络路径记录；UI/文档已说明本地发现暴露，不承诺隐藏 IP。
- **Signaling 保留：** 当前 signaling room、邀请 code 和候选/SDP queue 是进程内存结构，无数据库持久化；邀请默认 120 秒，wait/session TTL 分别由启动配置设置为 300/3600 秒，服务重启会丢失状态。此结论来自代码结构和单元测试，不代表真实容器日志、反代访问日志、崩溃转储、系统 journal、云 provider telemetry 均已审计。
- **TURN 运维：** `deploy/connectivity/README.md` 要求至少 32-byte 随机 shared secret、TURN TLS certificate/key、可达 UDP/TCP 端口与 10 分钟短时凭证。秘密与证书轮换、证书到期告警、半同步回滚和真实防火墙映射尚未执行；本机 preflight 只做静态配置检查。
- **加密与依赖：** 首方 Cargo package 元数据声明 MIT；RDP 专用脚本只核验 RDP connector 可达依赖的 permissive SPDX 选择。[兼容协议选择记录](../../../docs/compatibility-protocol-selection.md)记载该图在 Windows/macOS target 各 321 个 package 的检查结果通过，但它不是全产品 SBOM。新增 [Rust 源码依赖清单工具与范围说明](../../../docs/dependency-inventory.md)，可生成 SPDX 2.3 JSON 与 scope sidecar，按 Cargo root/target 解析 normal/build 依赖并排除 dev-only；记录 host build/proc-macro 边界、源码 archive checksum、未知许可证 pending，以及可选产物/Cargo.lock/清单 SHA-256 绑定。离线 metadata 的 target 为调用者声明；脚本自行采集时固定 locked/offline/filter-platform。该清单明确是 partial、not binary-composition verified，Git/私有 registry URL 和本地路径不输出。Gradle 传递依赖、Apple SDK/系统运行时、容器与 driver 尚未覆盖；没有声称统一 release SBOM、许可证批准、漏洞扫描或独立审计通过，尚未改动 release workflow。
- **兼容协议：** RDP/Apple endpoint 的真实证书、安全模式、认证和画面/input 尚未可用验收；兼容入口禁用。移动 Agent 的 viewer 显示、CPU/内存/电量和端到端延迟验收仍不完整；iOS signing/ReplayKit 设备 gate pending。
- **外部/独立验收：** 当前没有 operator-owned 公网 DNS/证书/防火墙和至少两个不同网络的真实终端证据，也未有非实现作者完成的安全审阅。不得将 CI、本机 Compose、单元测试或已整理的审阅资料包称作生产安全审计通过。

## 需独立审阅者填写

以下项目必须由非本 change 实现作者的审阅者填写。资料包作者不得代填审阅结论。

| 字段 | 状态 |
|---|---|
| 审阅者（独立于实现） | pending |
| 被审阅 commit/tag、平台和 artifact digest | pending |
| 审阅日期、范围、排除项与方法 | pending |
| 发现、严重度、复现条件及证据引用 | pending |
| 修复验证、风险接受人和剩余问题 | pending |
| 最终 disposition | **pending；不得标为审计通过** |

审阅者至少应覆盖 PAKE/AEAD 实现与跨平台 FFI、降级与错误处理、信令 bearer/候选保留和日志、ICE/TURN 元数据边界、密钥/证书生命周期、平台发布签名/身份、第三方依赖许可/SBOM 与已知未验收 endpoint。任何排除项须在最终意见中说明理由及影响。
