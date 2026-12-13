# Tasks

## 1. 协议、许可证与安全 PoC

- [ ] 1.1 在受控 Windows Pro/Server endpoint 上以 IronRDP 0.12/0.13 low-level connector/session PoC 完成 CredSSP/NLA、TLS 和证书验证 callback、桌面图像输出及键鼠输入；确认禁用 TLS-only/legacy 安全协商；覆盖错误凭据、未信任证书和断线，并记录 MSRV、feature/license 清单与构建依赖。
  - 已加入 `crates/rdp-connector` 和 `rdp-poc`：low-level connector/session、rustls strict certificate callback、CredSSP-only 协商、Set-1 输入映射、首帧输出及按需 PPM frame 导出；5 个安全/input 集成测试与 1 个凭据移交单测通过。MSRV 1.94；Windows、macOS target 依赖图 license checker 均通过；macOS target check 通过。真实 Windows Pro/Server endpoint 尚未提供，因此首帧、真实输入、错误密码和断线仍未验收；Windows 本地交叉检查另受缺少 MinGW GCC 限制，任务不勾选。
- [ ] 1.2 在受控 macOS Screen Sharing endpoint 上探测实际通告的 RFB/Apple 安全类型，分别验证 Apple ARD、Apple 原生 `vnc://` 客户端和 VNC compatibility-password 配置；抓包确认认证后 framebuffer/keyboard 是否加密，禁止记录真实凭据，产出安全类型/系统版本/客户端矩阵。
  - 已对受控局域网 Mac `192.168.1.102` 做无凭据探测：服务回应 `RFB 003.889`，通告安全类型 30/33/36/35，无 VNCAuth type 2；未在探测中发送安全类型选择或凭据。用户随后用授权账号通过原生 `vnc://` Screen Sharing 连接成功，本机 socket 确认 TCP 会话已建立。当前仍未知该会话选择了哪种安全类型；没有权限读取 packet capture，因此尚未确认认证后的 framebuffer/input 是否加密。Apple 官方文档与 `vnc-rs` 证据确认 type 30 后 RFB framebuffer/input 不加密。VNC compatibility-password、错误凭据和安全载荷验证仍待完成，任务不勾选。
- [x] 1.3 依据两个 PoC 写出 connector 选择记录：RDP 内嵌方案、Apple 内嵌或系统 app 路径、每种模式允许的加密等级与网络可达要求；`cargo test -p screenbridge-core`、license 检查脚本和设计矩阵均通过后才继续实现。
  - 选择矩阵见 [`docs/compatibility-protocol-selection.md`](../../../docs/compatibility-protocol-selection.md)：RDP 选 IronRDP low-level 候选并仅允许 CredSSP/NLA+严格 TLS/证书策略；Apple 暂只用系统 `vnc://` viewer，所有未验证内嵌模式关闭；两者只接受当前网络可达的 endpoint，ScreenBridge ICE/TURN unsupported。`cargo test -p screenbridge-core` 99 项通过；Windows GNU 与 macOS license graph 各 321 个包通过；OpenSpec strict 通过。真实 endpoint 验收仍由 1.1/1.2 跟踪，在通过前不会启用兼容 connector 产品入口。

## 2. 共享协议选择与连接状态

- [ ] 2.1 新增向后兼容的协议和 target 模型，旧配置缺少协议字段时默认为 ScreenBridge；用 Rust 序列化测试验证既有设备、网络路径和 ScreenBridge 凭据不变。
- [ ] 2.2 定义 connector capability 与状态接口，统一连接中、已连接、失败、断开、frame/input、显示器和重连能力；以 fake connector 测试能力限制、失败原因保留和状态转换。
- [ ] 2.3 在 Windows GPUI 与 macOS 主窗口增加独立的协议选择和目标字段，按目标类型显示 host/port/username/password 提示；跑 UI 测试、Swift parse 和桌面构建确认用户切协议时不会隐式改变 network path。

## 3. Windows RDP connector

- [ ] 3.1 将经 1.1 验证的 IronRDP 客户端接入共享 connector adapter，映射图像更新和 Set-1/HID 输入到 Windows 与 macOS desktop viewer；用本机测试 endpoint 验证认证后收到首帧、输入生效、缩放/断线状态正确。
- [ ] 3.2 仅启用经验证的 CredSSP/NLA 握手（禁用 RDP legacy TLS-only/Standard security negotiation），使用 rustls strict 校验与 endpoint-scoped 证书确认，实施凭据隔离和脱敏日志；对不支持该握手或不能验证证书的服务端 fail closed，并测试该拒绝路径。
- [ ] 3.3 为 Windows Home、RDP 服务关闭/防火墙阻断、凭据错误和未信任证书添加中文说明与帮助文档；运行 Windows/macOS 单测和构建验证 UI 不声称 ScreenBridge 文件、剪贴板或隐私屏功能可用。

## 4. Apple Screen Sharing connector

- [ ] 4.1 实现基于 1.2 结果的 Apple connector：只使用经验证的全会话加密安全类型；若 macOS 目标只提供无法满足策略的 RFB type，显示明确的安全原因，并按设计启动系统 `vnc://` handler 或拒绝连接，不复用 type 30 未加密 framebuffer/input。
- [ ] 4.2 把 framebuffer、键鼠、分辨率和连接状态映射到 ScreenBridge desktop viewer；在 macOS 与 Windows viewer 上跑受控 Mac endpoint 实测，覆盖授权账号、错误凭据、锁屏、服务未启用和会话断开。
- [ ] 4.3 记录 Apple Silicon 高性能共享与普通 RFB 的独立能力，不把 HPS 承诺给 Windows viewer；更新隐私/安全说明并通过 Apple connector 自动化测试和桌面 CI。

## 5. 网络边界与跨端验收

- [ ] 5.1 为各 connector 声明可用路径；对当前没有兼容目标端 signaling/gateway 的 RDP 和 Apple 会话，选择自托管 ICE/TURN 时显示 unsupported，不误报互联网直连/中继；测试不发生 ScreenBridge 协议回退。
- [ ] 5.2 完成协议选择、凭据隔离、会话能力和错误场景的 Windows/macOS 集成测试；重跑 ScreenBridge LAN v3、ICE direct、TURN relay、iOS/Android 控制端 CI 并验证默认 ScreenBridge 连接未回归。
- [x] 5.3 更新 README 和连接指南，列出 Windows/macOS host prerequisites、认证数据流、Apple/VNC 安全模式、直接可达性和本 change 实际支持矩阵；运行 OpenSpec strict 和 `git diff --check`，提交单独 change。
  - [兼容协议连接指南](../../../docs/compatibility-connection-guide.md)已从README路线图链接，覆盖 Windows edition/服务/账户/TLS 前置条件、协议独立的认证流、Apple RFB 安全类型与系统 viewer 边界、HPS 与普通 RFB 差异、直接可达性要求和当前支持矩阵。2026-12-13 快照区分了已实现的 RDP adapter/独立平台 viewer 候选与尚未接入产品工厂的状态；Apple 仍只有无凭据 URL/外部交接计划；两者入口继续关闭。通过OpenSpec strict、本地链接检查及 `git diff --check`，文档与边界证据单独提交；真实 endpoint 验收仍由 1.1/1.2/3.1/4.2 记录，不把本地候选测试当作实机支持。

## Handoff

- 受控 RDP/Apple endpoint、设备矩阵和接手步骤见 [跨设备验收交接](../../../docs/handoff-device-validation.md)。真实 endpoint 验收是 connector 启用门槛，不能以构建或端口探测替代。
