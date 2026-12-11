# Design

## Context

See proposal.md - Why. 当前 viewer 以 `SessionRequest` 和 ScreenBridge v3 `Client` 为入口，连接过程直接依赖 SPAKE2、v3 Hello、H.264/HEVC 帧、输入发送器和 ScreenBridge 专用菜单；Windows GPUI 和 macOS Swift viewer 分别持有桌面事件/画面循环。`NetworkPathPolicy` 已存在，但 signaling 注释和现有 change 明确它只让参与会合的 ScreenBridge host/viewer 建立 ICE/TURN 会话。

协议可行性调研得到以下证据：

| 方案 | 可复用点 | 重要限制 |
|---|---|---|
| RDP | IronRDP meta crate 0.17.0 为 MIT OR Apache-2.0，列出 TLS/NLA/CredSSP 与 native client；其配套高层 crate 版本仍映射到 `ironrdp-connector` 0.10 / `ironrdp-tls` 0.2。当前 PoC 使用独立发布的 low-level `ironrdp-connector`/`ironrdp-session` 0.12/0.13 系列（MIT OR Apache-2.0），其中 `ironrdp-tls` 0.3 增加 strict platform-root validation 和 endpoint certificate callback。 | ActiveX 是 Windows COM 控件，不能作为 macOS 的统一实现。IronRDP `ironrdp-client` 0.1.0 高层 `RdpClient` 直接调用 `ironrdp-tls` 0.2 的默认升级路径，而该版本没有可配置证书验证并接受无效证书；不得直接使用该路径。RDP 目标必须已启用服务并接受入站连接；Home 等不能作为 RDP host 的 edition 会失败。使用 RDP Gateway 与 ScreenBridge 自有 TURN 是不同路径能力。 |
| Apple Screen Sharing / RFB | macOS 的 `com.apple.ScreenSharing` app 注册 `vnc://` URL scheme，可由 ScreenBridge 的连接入口调用。`vnc-rs` 0.6.1 是 MIT OR Apache-2.0、纯 Rust RFB 客户端，只实现 Apple ARD security type 30；其仓库验证记录报告曾与内置 macOS 服务互通。已对局域网 `192.168.1.102:5900` 做无凭据 probe，收到 `RFB 003.889`，服务通告 30/33/36/35，不含 VNCAuth type 2。 | Apple 官方指南警告非 Apple VNC 控制数据可能未加密且 VNC password 存储不安全；`vnc-rs` 说明 type 30 认证后的 RFB 流不加密。type 33/35/36 的完整会话保护及系统 viewer behavior 尚未验证。Apple 高性能屏幕共享要求两端 Apple Silicon Mac、macOS Sonoma 或更新版本、UDP 5900–5902，Windows viewer 不满足条件。 |
| 其他 VNC 引擎 | LibVNCClient 文档列出 Apple ARD、TLS、VeNCrypt 等安全类型。 | LibVNCServer/Client 为 GPL-2.0-or-later；ScreenBridge 当前 MIT 代码不能直接链接该库而不处理整体分发许可。 |

调研来源：

- Microsoft Learn: [Remote Desktop ActiveX control](https://learn.microsoft.com/en-us/windows/win32/termserv/remote-desktop-activex-control)；[Remote Desktop Protocol](https://learn.microsoft.com/en-us/windows/win32/termserv/remote-desktop-protocol)
- IronRDP: [README and feature matrix](https://github.com/Devolutions/IronRDP)；[`ironrdp` meta crate 0.17.0](https://crates.io/crates/ironrdp/0.17.0)；[`ironrdp-connector` 0.12.0](https://crates.io/crates/ironrdp-connector/0.12.0)；[`ironrdp-tls` certificate-validation API 0.3.0](https://docs.rs/ironrdp-tls/0.3.0/ironrdp_tls/)
- FreeRDP: [README](https://github.com/FreeRDP/FreeRDP)；[LICENSE](https://github.com/FreeRDP/FreeRDP/blob/master/LICENSE)
- Apple Remote Desktop User Guide: [Encrypt network data](https://support.apple.com/guide/remote-desktop/encrypt-network-data-apdfe8e386b/mac)；[Set up a VNC computer](https://support.apple.com/guide/remote-desktop/set-up-a-computer-running-vnc-software-apdbed09830/mac)；[High Performance screen sharing](https://support.apple.com/guide/remote-desktop/use-high-performance-screen-sharing-apdf8e09f5a9/mac)
- RFB candidates: [vnc-rs](https://github.com/HsuJv/vnc-rs) and [LibVNCServer](https://github.com/LibVNC/libvncserver)

## Goals / Non-Goals

**Goals:**

- 给协议类型、连接目标、认证材料和会话能力建立与现有 v3 `Params` 分离的模型。
- 首期为 Windows/macOS 桌面 viewer 规划自有的协议选择入口，并比较可嵌入连接与系统原生 connector 的安全和维护代价。
- 在连接开始前确定每个 connector 支持的路由能力；兼容目标未参与 ScreenBridge signaling 时，拒绝把它伪装成 ICE/TURN 会话。
- 在真实 Windows RDP 与 macOS Screen Sharing endpoint 上做协议、认证和加密验收，不将单元测试或一次成功握手当作安全验证。

**Non-Goals:**

- 不更改 ScreenBridge v3 握手、TCP/UDP framing、PAKE 或 TURN relay。
- 不实现 Windows RDP host 或 Apple Screen Sharing host；连接目标继续使用操作系统已提供的服务。
- 首期不承诺 iOS/Android viewer 支持 RDP/RFB，不声称支持 Apple Silicon 专属的高性能 Screen Sharing transport。
- 不通过取消证书校验、降级到 VNC type 2/未加密 RFB，或把 RDP 账号密码塞入 ScreenBridge PAKE 来提升“连通率”。

## Decisions

### 用类型化 connector 接口承接非 v3 会话

添加协议枚举和分别校验的目标参数：ScreenBridge target 保留邀请码、PAKE 密码和 ICE 策略；RDP target 使用主机/端口、用户名和受控的认证材料；Apple target 使用 Screen Sharing 服务地址与 Apple 支持的认证模式。connector 输出公共的连接状态、原生分辨率、画面帧、输入事件和可用功能集合，view 层继续使用本机渲染和输入呈现。不要把 RDP/RFB 伪装成 v3 `Client` 或填造 `SessionInfo`。

备选方案是在 `SessionRequest` 增加可选字段并让所有协议都走 `net::connect`。该方案把协议特有的凭据和会话 capability 混入 PAKE 参数，也错误暗示所有连接都支持同一个 wire protocol，因此不采用。

### RDP 首选可嵌入的 Rust 实现，并设置安全握手基线

先以 IronRDP 0.12/0.13 low-level connector/session modules 做 Windows/macOS 桌面 spike：与项目 workspace 的 `p256 0.14.0` 可共存，且 `ironrdp-tls` 0.3 可用 rustls strict certificate validation 或用户对特定 endpoint 的单次确认 callback。IronRDP 0.17 meta crate 配套的 `ironrdp-client` 0.1 高层 TLS 入口使用 `ironrdp-tls` 0.2，该版本不暴露证书确认策略并接受无效证书，因此不直接采用这条高层入口。协议配置要求 CredSSP/NLA，并关闭 legacy TLS-only negotiation；先只接入 desktop decode/input path，音频、clipboard、drive redirection 和 RDP Gateway 不随首个 viewer 自动开放。

FreeRDP 是备选：Apache-2.0、平台覆盖成熟，但作为 C/CMake 子构建会增加 Windows/macOS SDK、静态库和 SBOM/许可证维护。Windows ActiveX 控件保留为 Windows-only fallback 研究项，不能作为 macOS 主方案。RDP spike 必须拒绝未加密和 TLS-only legacy negotiation；服务器证书校验/信任确认需要单独 UI，不能关闭校验来绕过自签名证书问题。

### Apple 连接按加密能力选择内嵌或系统 connector

ScreenBridge 自己提供 Apple Screen Sharing 连接入口。先测试 Apple 内置服务已观测到的 30/33/35/36 RFB 安全类型和每种模式的完整会话保护：type 30 只能视为身份认证，不能据凭据块加密推断后续 framebuffer/input 已加密。若可嵌入的 Apple 类型未能保护整个会话，则不得把 `vnc-rs` type 30 作为公网或无提示的安全连接；ScreenBridge 可通过 macOS `vnc://` handler 启动 Apple 的系统 Screen Sharing app，并将其标记为外部窗口/系统托管会话，或将嵌入式 Apple connector 标为不可用。真正的内嵌 path 只有在安全类型、证书/主机身份处理和实机互通都通过后才启用。

LibVNCClient 不作为默认依赖，因为其 GPL-2.0-or-later 许可与当前发行策略不兼容。Apple 的 High Performance screen sharing 是 Apple Silicon Mac 到 Mac 的专属能力，不能作为 Windows viewer 的替代 RFB connector。

### 网络路径能力由 connector 声明，不由 UI 假设

现有自托管 signaling 只能替正在运行的 ScreenBridge peer 建立 ICE/TURN。标准 RDP 或 Apple Screen Sharing 服务没有 ScreenBridge peer 来交换 ICE candidate，因此兼容 connector 首期只接受可直接到达的 endpoint；RDP Gateway、端口转发或 VPN 属于 endpoint/网络配置，不冒充 ScreenBridge TURN。后续若要让兼容协议走自有 relay，需要另外设计 endpoint-side gateway/agent 和凭据范围，不在本 change 中隐含新增。

连接表单先选协议，再根据 connector 能力显示地址、端口、凭据、路径和平台要求。若当前网络策略只适用于 ScreenBridge，界面需说明其不作用于兼容 connector；遇到不可达路径时显示明确错误，不能改协议重试。

### 凭据按协议隔离且默认不持久化

RDP 的用户名/密码只进入 CredSSP/NLA connector，Apple account credentials 只进入对应的 Apple authentication connector。两者与 ScreenBridge 主机密码、PAKE 和邀请代码分离，不写常规日志/diagnostics；系统凭据库保存需要用户逐次显式选择。证书 pin/trust 记录、首次连接提示和删除入口与 ScreenBridge remembered hosts 分开。

## Risks / Trade-offs

- [IronRDP 的客户端 API、图形 codec 或 NLA 兼容性会随版本演进] → 锁定版本、跑 Windows/macOS 实机 RDP host 矩阵，并在 feature flags 中限制尚未验收的虚拟通道。
- [Apple 内置 Screen Sharing 的安全类型和系统版本存在差异] → 先做安全类型探测与抓包/真实服务互通；无法证明全会话加密时 fail closed 或交由 Apple 原生 app。
- [Apple 系统 app 的 `vnc://` connector 不在 ScreenBridge viewer window 内] → 状态和文案标为“由 macOS Screen Sharing 打开”，主产品连接入口仍由 ScreenBridge 控制；需要单独验收关闭、重试和返回行为。
- [兼容目标不参与 signaling，外网 NAT 后不可通过当前 TURN relay 连接] → 首期要求直接可达地址，显式说明公网直连前提；把通用 TCP gateway 作为后续独立设计，不借用 ICE/TURN 选项名。
- [旧 RDP 或 VNC mode 可能使用弱加密/不加密] → 配置基线 fail closed，显示服务端升级/启用 secure mode 的指引，不把“输入正确密码”当作安全状态。
- [跨桌面与移动 viewer 统一连接模型容易扩大改动] → 此 change 首期限制 Windows/macOS 桌面入口，先稳定 capability/event model，再单独评估移动端。

## Migration Plan

1. 在不改变现有连接默认值的前提下增加协议选择和兼容目标配置；未连接的旧设置继续解析为 ScreenBridge v3。
2. 用 feature flag 集成 RDP connector 和 Apple connector/系统 URL launcher；认证、证书和 capability 状态在会话窗口中分开显示。
3. 运行 Windows/macOS CI 与各自的实际协议 host 矩阵，确认 LAN v3、ICE direct/relay、自有中继、移动控制端没有回归。
4. 只有实际服务验收和许可证清单通过后才移除实验开关；任何 connector 可独立禁用，失败时不触碰 ScreenBridge v3 配置或 saved hosts。
