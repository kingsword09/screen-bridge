# 桌面兼容协议连接指南

状态快照：2026-12-13。当前 ScreenBridge 桌面界面已有协议和目标选择，但 **Windows RDP 与 Apple Screen Sharing 的连接及凭据入口均未开放**，因为真实服务端的安全与互通验收尚未完成。RDP 已有候选 adapter、共享会话 pump 与独立的 Windows/macOS 像素窗口；尚未由 ScreenBridge 产品工厂接入。Apple 仍只有无凭据的系统 viewer 交接计划，没有可执行 launcher 或内嵌 connector。本指南说明准备条件和实现边界，不代表这些 connector 已交付。任务及证据见 [兼容协议计划](../openspec/changes/compatibility-protocol-connectors/tasks.md)、[协议选择记录](compatibility-protocol-selection.md) 和 [本地边界验证](../openspec/changes/compatibility-protocol-connectors/local-boundary-validation-2026-12-13.md)。

## 先区分协议与网络路径

| 选择 | 被控端需要运行什么 | 默认控制端口 | 当前可用范围 |
|---|---|---|---|
| ScreenBridge | 支持 v3 的 ScreenBridge host | TCP 47800，媒体使用会话协商的 UDP 端口 | 桌面及移动控制端已有实现；各组合的实机覆盖以设备记录为准 |
| Windows RDP | Windows 自带的 Remote Desktop 服务 | TCP 3389 | IronRDP PoC、共享 DesktopConnector adapter、独立 Windows/macOS viewer 窗口候选；未接入产品工厂/UI，连接门控关闭 |
| Apple Screen Sharing | macOS 自带的 Screen Sharing 或经配置的 Remote Management 服务 | TCP 5900 | 安全模式仍在评估；内嵌与系统 app launcher 均未作为产品入口开放 |

兼容目标不需要安装 ScreenBridge host。它们也不参与 ScreenBridge 的信令会合，因此当前只接受控制端能直接路由到的 endpoint；用户已有的获准 VPN 或路由可以提供这条路径。RDP Gateway 是独立协议能力，本 connector 尚未实现。

**RDP/Apple 的 ScreenBridge ICE direct 和 TURN relay 均为 unsupported。** 共享路径模型中的 Auto/PreferDirect 对兼容目标只表示 DirectEndpoint，不代表执行 ICE。仅中继策略会被拒绝；不会改用 ScreenBridge v3、尝试另一种协议或修改已保存的 ScreenBridge 网络策略。一次 TCP 端口可达也不证明认证、加密和远程桌面可用。

## Windows RDP 服务端准备

1. 确认被控 Windows edition 能接受入站 RDP。当前目标验收范围为 Windows Pro/Enterprise 或可作为 RDP host 的 Windows Server；Windows Home 不能提供系统入站 Remote Desktop。Windows Home 可以作为控制端，这与能否作为 RDP host 是两件事。
2. 在被控端启用 Remote Desktop，保留 Network Level Authentication（NLA），并允许测试账户远程登录。域账户的域名、账户名与本地账户按服务器实际配置填写。
3. 确认控制端能到达正确的主机和服务端口，并由被控端管理员检查服务状态、允许来源和防火墙规则。连接拒绝或超时可能来自地址、路由、服务、策略或防火墙，不能仅据网络错误判断 Windows edition 或认定防火墙阻断。
4. 准备能验证服务器身份的 TLS 证书。PoC 使用严格的平台信任校验；平台信任失败时，只允许用户经可信的独立渠道确认该 endpoint 的准确 SHA-256 证书指纹。尚无产品证书确认/保存 UI，不应把其他主机的 pin 用于本目标。

认证数据流为：目标地址 → RDP 安全协商（只允许 CredSSP/NLA）→ TLS 证书验证或目标专属确认 → TLS 内的 CredSSP 账户认证 → 桌面会话。不接受 Standard RDP 或 legacy TLS-only；协商不满足基线时停止，不通过关闭 NLA 或证书校验重试。

RDP 账户名和密码仅供该 connector 使用，不进入 ScreenBridge PAKE、邀请码或 ScreenBridge 主机密码配置。共享凭据模型为易失类型；目前产品凭据输入框保持禁用，不能据此认为账户存储流程已实现。独立 PoC 的环境变量由本地安全输入流程提供；不要把真实值内联写入命令、终端记录或聊天。环境变量本身不保证隐藏 shell history，也不是系统凭据库。

真实验收仍需逐项记录证书信任与拒绝、正确/错误凭据、首帧、键鼠实际效果、断线和重连。当前 PoC 不声明音频、剪贴板、磁盘映射、ScreenBridge 文件传输或隐私屏可用。

## macOS Screen Sharing 服务端准备

1. 在被控 Mac 的“系统设置 → 通用 → 共享”启用 Screen Sharing；使用 Remote Management 的受管设备按管理员策略配置。允许指定测试账户，并确认控制端有到该服务的路由。
2. 区分 Mac 系统账户认证与允许 VNC 查看器使用兼容密码控制屏幕的选项。启用 VNC 兼容密码不等于获得全会话加密，也不能用成功登录推断后续画面和输入已加密。
3. 使用系统 Screen Sharing app 的人工设备测试时，在系统提示内输入凭据；地址仅包含主机和端口，不将用户名或密码放进 vnc URL。该测试由 macOS 管理认证与会话，ScreenBridge 不能据此声明已验证安全模式。

当前证据与安全决策如下：

| 模式 | 已知证据 | ScreenBridge 决策 |
|---|---|---|
| Apple ARD / RFB security type 30 | 可保护认证交换，但所评估实现随后以未加密 RFB 传输 framebuffer/input | 内嵌关闭，不作为满足全会话加密基线的候选 |
| Apple security types 33/35/36 | 曾由一台受控 Mac 通告；实际选型与完整会话保护仍未验证 | 不启用内嵌 connector，不推测其加密状态 |
| 通用 VNC / VNCAuth type 2 | 与 Apple 系统账户模式不同；未取得该目标配置/互通的验收结果 | 不自动降级到该模式 |
| macOS 系统 Screen Sharing app | 历史人工测试能登录，未确认实际协商类型及认证后的载荷保护 | 作为系统托管方案候选；已有无凭据URL与外部交接状态的纯候选计划；可执行产品launcher仍未接入/验收 |
| Apple High Performance Screen Sharing | Apple 文档要求两端 Apple Silicon Mac、macOS Sonoma 或更新版本及相应 UDP 5900–5902 可达性 | 与普通 RFB 独立；不承诺 Windows viewer 或当前 ScreenBridge connector 支持 |

Apple 认证流不能复用 ScreenBridge PAKE。若未来采用系统 app 路径，账户输入由系统 viewer 处理，界面必须标注外部窗口/系统托管；只有实际安全类型、主机身份处理及认证后画面/输入保护通过设备验证，才可启用内嵌路径。

## 当前支持矩阵与验收缺项

| 控制端 → 服务端 | 实现状态 | 真实设备证据 | 尚缺的验收 |
|---|---|---|---|
| Windows/macOS 桌面 → Windows RDP | 共享协议模型/界面、候选 adapter、独立平台像素窗口与有界 session pump 已实现；未接入产品工厂/UI，产品连接仍关闭 | 当前没有可复核的 RDP endpoint 首帧/输入通过记录；本地 fake、合成像素与 renderer checks 仅验证候选边界 | CredSSP/NLA、TLS/证书、账户、首帧/输入、错误路径，以及把候选会话接入产品连接和桌面 viewer |
| macOS 桌面 → macOS Screen Sharing | 已规划系统 app 候选；产品 launcher/内嵌 connector 未开放 | 历史人工系统 viewer 登录；RFB 通告探测 | 实际安全类型、认证后加密、锁屏/断线、系统托管状态与返回行为 |
| Windows 桌面 → macOS Screen Sharing | 内嵌 connector 未开放；无 macOS 系统 viewer 路径 | 未验收 | 可满足全会话保护的跨平台 connector 及真实互通 |
| iOS/Android 控制端 → RDP/Apple | 不在本 change 首期范围 | 未验收 | 后续独立方案与平台验证 |

本 change 的编译、序列化、状态机、能力门控和 PoC 自动化测试只证明相应代码行为。它们不替代真实 endpoint 互通，也不证明已运行 Windows/macOS 全部 CI。所有兼容会话功能必须根据 connector 实际报告的 capability 开放；不得继承 ScreenBridge 的音频、文件、剪贴板、多显示器或隐私屏承诺。

设备/路由与签名等外部条件集中记录于 [验收交接](handoff-device-validation.md)。源码状态与目标验收变化后应更新本矩阵。

## 依据

- [Microsoft：如何使用远程桌面](https://support.microsoft.com/windows/how-to-use-remote-desktop-5fe128d5-8fb1-7a23-3b8a-41e636865e8c)
- [Apple：加密 Remote Desktop 网络数据](https://support.apple.com/guide/remote-desktop/encrypt-network-data-apdfe8e386b/mac)
- [Apple：设置运行 VNC 软件的电脑](https://support.apple.com/guide/remote-desktop/set-up-a-computer-running-vnc-software-apdbed09830/mac)
- [Apple：High Performance Screen Sharing](https://support.apple.com/guide/remote-desktop/use-high-performance-screen-sharing-apdf8e09f5a9/mac)
- 当前本地实现：[协议/凭据模型](../crates/core/src/config.rs)、[connector 能力与路径](../crates/core/src/connector.rs)、[RDP PoC](../crates/rdp-connector/src/lib.rs)、[桌面连接门控](../crates/ui/src/state.rs)。
