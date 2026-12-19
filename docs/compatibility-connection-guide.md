# 桌面兼容协议连接指南

状态快照：2026-12-15。ScreenBridge 桌面界面有协议和目标选择。**Windows RDP 内嵌连接仍关闭。** macOS 上新增了用户显式点击才会调用的 Apple 系统 viewer 交接：只传递经验证的无凭据 `vnc://host:port` 地址；它不是 ScreenBridge 会话，不报告连接成功，也不验证实际 RFB 安全类型、认证、全会话加密、画面/input 或断开状态。若用户不接受系统 viewer 的身份/安全提示，应取消；不要把交接结果当作安全验收。RDP 已有候选 adapter、共享会话 pump 与独立的 Windows/macOS 像素窗口，但仍未由 ScreenBridge 产品工厂接入。新增的 [`tools/probe_rfb_security_types.py`](../tools/probe_rfb_security_types.py) 只做单目标、无凭据的 banner/security-type 广告读取，不会选择安全类型或请求画面；最近登记的目标探测超时，当前无新安全模式观测。任务及证据见 [兼容协议计划](../openspec/changes/compatibility-protocol-connectors/tasks.md)、[协议选择记录](compatibility-protocol-selection.md) 和 [本地边界验证](../openspec/changes/compatibility-protocol-connectors/local-boundary-validation-2026-12-13.md)。

## 先区分协议与网络路径

| 选择 | 被控端需要运行什么 | 默认控制端口 | 当前可用范围 |
|---|---|---|---|
| ScreenBridge | 支持 v3 的 ScreenBridge host | TCP 47800，媒体使用会话协商的 UDP 端口 | 桌面及移动控制端已有实现；各组合的实机覆盖以设备记录为准 |
| Windows RDP | Windows 自带的 Remote Desktop 服务 | TCP 3389 | IronRDP PoC、共享 DesktopConnector adapter、独立 Windows/macOS viewer 窗口候选；未接入产品工厂/UI，连接门控关闭 |
| Apple Screen Sharing | macOS 自带的 Screen Sharing 或经配置的 Remote Management 服务 | TCP 5900 | macOS 可由用户显式交给系统 app；系统托管且安全未验证，不是 ScreenBridge connector 会话。嵌入式 RFB 关闭 |

兼容目标不需要安装 ScreenBridge host。它们也不参与 ScreenBridge 的信令会合，因此当前只接受控制端能直接路由到的 endpoint；用户已有的获准 VPN 或路由可以提供这条路径。RDP Gateway 是独立协议能力，本 connector 尚未实现。

**RDP/Apple 的 ScreenBridge ICE direct 和 TURN relay 均为 unsupported。** 共享路径模型中的 Auto/PreferDirect 对兼容目标只表示 DirectEndpoint，不代表执行 ICE。仅中继策略会被拒绝；不会改用 ScreenBridge v3、尝试另一种协议或修改已保存的 ScreenBridge 网络策略。一次 TCP 端口可达也不证明认证、加密和远程桌面可用。

## Windows RDP 服务端准备

1. 确认被控 Windows edition 能接受入站 RDP。当前目标验收范围为 Windows Pro/Enterprise 或可作为 RDP host 的 Windows Server；Windows Home 不能提供系统入站 Remote Desktop。Windows Home 可以作为控制端，这与能否作为 RDP host 是两件事。
2. 在被控端启用 Remote Desktop，保留 Network Level Authentication（NLA），并允许测试账户远程登录。域账户的域名、账户名与本地账户按服务器实际配置填写。
3. 确认控制端能到达正确的主机和服务端口，并由被控端管理员检查服务状态、允许来源和防火墙规则。连接拒绝或超时可能来自地址、路由、服务、策略或防火墙，不能仅据网络错误判断 Windows edition 或认定防火墙阻断。
4. 准备能验证服务器身份的 TLS 证书。PoC 使用严格的平台信任校验；平台信任失败时，只允许用户经可信的独立渠道确认该 endpoint 的准确 SHA-256 证书指纹。尚无产品证书确认/保存 UI，不应把其他主机的 pin 用于本目标。

认证数据流为：目标地址 → RDP 安全协商（只允许 CredSSP/NLA）→ TLS 证书验证或目标专属确认 → TLS 内的 CredSSP 账户认证 → 桌面会话。不接受 Standard RDP 或 legacy TLS-only；协商不满足基线时停止，不通过关闭 NLA 或证书校验重试。

RDP 账户名和密码仅供该 connector 使用，不进入 ScreenBridge PAKE、邀请码或 ScreenBridge 主机密码配置。共享凭据模型为易失类型；目前产品凭据输入框保持禁用，不能据此认为账户存储流程已实现。独立 PoC 的 host、username、domain、port、证书 pin 和帧输出路径仍由环境变量配置；密码只从重定向的非 TTY stdin 读取，最长4096字节，旧密码环境变量会被拒绝。不要在交互式终端直接输入真实密码，也不要把密码内联写入命令、终端记录或聊天。stdin 不会自动保护上游凭据提供器、管道创建者或进程外副本；环境变量也不是系统凭据库。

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
| macOS 系统 Screen Sharing app | 历史人工测试能登录，未确认实际协商类型及认证后的载荷保护；当前连接表单可通过单独按钮显式调用系统 app | 仅作为系统托管的外部交接；ScreenBridge 状态不会变为 Connected，也不宣称认证/会话加密已验证。用户须独立核验目标与系统提示 |
| Apple High Performance Screen Sharing | Apple 文档要求两端 Apple Silicon Mac、macOS Sonoma 或更新版本及相应 UDP 5900–5902 可达性 | 与普通 RFB 独立；不承诺 Windows viewer 或当前 ScreenBridge connector 支持 |

Apple 认证流不能复用 ScreenBridge PAKE。当前显式系统 app 交接只把无凭据目标 URL 交给 macOS `com.apple.ScreenSharing`；系统账户输入留在系统 viewer，ScreenBridge 不监视它的状态。该路径没有全会话加密证明，不能作为 ScreenBridge 安全 connector 或敏感会话的验收证据。只有实际安全类型、主机身份处理及认证后画面/input 保护通过设备验证，才可启用内嵌路径。

RFB version/security-type 探针命令示例（每次只探测一个获准目标）：

~~~sh
python3 tools/probe_rfb_security_types.py \
  --host "$RFB_HOST" \
  --port 5900 \
  --target-id controlled-mac
~~~

先由操作者将 `RFB_HOST` 设为单个已获准目标。探针只写入客户端协议版本并读取服务端通告；无认证、类型选择、屏幕请求或后续连接。报告会省略目标主机地址。超时只说明本次不可达，不判断主机、防火墙或安全策略原因。

## 当前支持矩阵与验收缺项

| 控制端 → 服务端 | 实现状态 | 真实设备证据 | 尚缺的验收 |
|---|---|---|---|
| Windows/macOS 桌面 → Windows RDP | 共享协议模型/界面、候选 adapter、独立平台像素窗口与有界 session pump 已实现；未接入产品工厂/UI，产品连接仍关闭 | 当前没有可复核的 RDP endpoint 首帧/输入通过记录；本地 fake、合成像素与 renderer checks 仅验证候选边界 | CredSSP/NLA、TLS/证书、账户、首帧/输入、错误路径，以及把候选会话接入产品连接和桌面 viewer |
| macOS 桌面 → macOS Screen Sharing | 用户可明确触发系统 app 交接；非 ScreenBridge 会话，不读取连接状态；内嵌 connector 关闭 | 历史人工系统 viewer 登录；无当前协商类型或传输保护结论 | 当前 RFB安全类型/凭据/加密；系统提示身份核验、锁屏、断开和返回体验。交接本身不计 connector 验收 |
| Windows 桌面 → macOS Screen Sharing | 内嵌 connector 未开放；Windows 无 macOS 系统 app 交接路径 | 未验收 | 可满足全会话保护的跨平台 connector 及真实互通 |
| iOS/Android 控制端 → RDP/Apple | 不在本 change 首期范围 | 未验收 | 后续独立方案与平台验证 |

本 change 的编译、序列化、状态机、能力门控和 PoC 自动化测试只证明相应代码行为。它们不替代真实 endpoint 互通，也不证明已运行 Windows/macOS 全部 CI。所有兼容会话功能必须根据 connector 实际报告的 capability 开放；不得继承 ScreenBridge 的音频、文件、剪贴板、多显示器或隐私屏承诺。

设备/路由与签名等外部条件集中记录于 [验收交接](handoff-device-validation.md)。源码状态与目标验收变化后应更新本矩阵。

## 依据

- [Microsoft：如何使用远程桌面](https://support.microsoft.com/windows/how-to-use-remote-desktop-5fe128d5-8fb1-7a23-3b8a-41e636865e8c)
- [Apple：加密 Remote Desktop 网络数据](https://support.apple.com/guide/remote-desktop/encrypt-network-data-apdfe8e386b/mac)
- [Apple：设置运行 VNC 软件的电脑](https://support.apple.com/guide/remote-desktop/set-up-a-computer-running-vnc-software-apdbed09830/mac)
- [Apple：High Performance Screen Sharing](https://support.apple.com/guide/remote-desktop/use-high-performance-screen-sharing-apdf8e09f5a9/mac)
- 当前本地实现：[协议/凭据模型](../crates/core/src/config.rs)、[connector 能力与路径](../crates/core/src/connector.rs)、[RDP PoC](../crates/rdp-connector/src/lib.rs)、[桌面连接门控](../crates/ui/src/state.rs)。
