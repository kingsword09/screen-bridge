# 桌面兼容协议选择记录

这份记录对应 `compatibility-protocol-connectors` change 的 PoC 阶段。它区分“协议如何控制桌面”和“网络如何到达服务端”；RDP/Apple Screen Sharing 当前没有 ScreenBridge peer，因此不能直接复用 ScreenBridge ICE/TURN。

## 当前证据

| 协议 | 依赖/许可证 | 当前本地验证 | 允许进入产品的安全基线 | 尚缺证据 |
|---|---|---|---|---|
| Windows RDP | IronRDP 0.17.0 及子 crate，MIT OR Apache-2.0；workspace 需要 Rust 1.94 级别的 IronRDP 版本 | `screenbridge-rdp-connector` 已能编译；5 个安全/input 集成测试加 1 个凭据移交单测覆盖 CredSSP/NLA、legacy security 拒绝、证书 pin 决策和 Set-1 鼠标/键盘映射 | 只允许 CredSSP/NLA；关闭 Standard RDP 与 TLS-only；rustls strict 平台根证书校验，用户确认只作用于当前 endpoint 的证书指纹；凭据移入 IronRDP connector 后清空配置副本，不能进入 ScreenBridge PAKE 或日志 | 受控 Windows Pro/Server endpoint 的首帧、输入、错误密码、证书拒绝和断线实测；当前环境没有 RDP host |
| Apple Screen Sharing / RFB | `vnc-rs` 0.6.1 为 MIT OR Apache-2.0；LibVNCClient 为 GPL-2.0-or-later，默认不纳入发行 | 本机可确认 macOS 的 `com.apple.ScreenSharing` app 注册 `vnc://`；Apple 官方文档说明内置服务与 VNC compatibility-password 的安全差异；本机 5900 未监听，未做真实握手 | 只有能证明认证后 framebuffer/input 也受保护的 Apple 安全模式才可内嵌；Apple ARD type 30 的凭据认证不能单独视为全会话加密；否则明确启动系统 Screen Sharing app 或拒绝弱 VNC | 受控 macOS Screen Sharing endpoint 的安全类型探测、抓包和真实账号/锁屏互通 |

## RDP PoC 构建信息

- crate：`crates/rdp-connector`
- Rust：本机 `rustc 1.100.1`；IronRDP 0.12 系列 workspace metadata 的 MSRV 为 Rust 1.94，`screenbridge-rdp-connector` 已显式声明 `rust-version = "1.94"`。
- 主要依赖：`ironrdp-connector`、`ironrdp-session`、`ironrdp-pdu`、`ironrdp-async`、`ironrdp-tokio`、`ironrdp-tls`，均 MIT OR Apache-2.0；Windows 和 macOS target 的 321 包传递依赖均通过 SPDX permissive-license 检查，未发现 GPL 依赖。
- 验证命令：

  ```sh
  cargo test -p screenbridge-rdp-connector
  cargo tree -p screenbridge-rdp-connector --depth 1
  python3 tools/check-rdp-licenses.py --target x86_64-pc-windows-gnu
  python3 tools/check-rdp-licenses.py --target x86_64-apple-darwin
  ```

- 真实 PoC 命令使用环境变量传递凭据，避免密码出现在 shell history。命令先试 CredSSP/NLA、TLS 和服务器证书；证书不在系统信任库时，只接受用户通过目标专属 SHA-256 pin 明确确认的证书。测试代码把密码移入 IronRDP connector，并将原配置副本清空：

  ```sh
  SCREENBRIDGE_RDP_POC_HOST=... \
  SCREENBRIDGE_RDP_POC_USERNAME=... \
  SCREENBRIDGE_RDP_POC_PASSWORD=... \
  SCREENBRIDGE_RDP_POC_CERT_SHA256=... \
  cargo run -p screenbridge-rdp-connector --bin rdp-poc
  ```

  不设置 `SCREENBRIDGE_RDP_POC_CERT_SHA256` 时，证书确认 callback 会拒绝未知证书，并只打印 SHA-256 指纹；这不是“允许所有证书”的开发后门。

  可选设置 `SCREENBRIDGE_RDP_POC_FRAME_OUT=/private/tmp/rdp-frame.ppm` 将首帧保存为 PPM，方便确认不是只有握手成功。

- 当前可用 target 证据：本机没有受控 Windows Pro/Server RDP endpoint；Windows GNU 交叉构建也缺 `x86_64-w64-mingw32-gcc`。macOS target Rust check 可执行，但不能替代 Windows RDP endpoint 互通。
- 本机 Apple endpoint：macOS 13.7.8 Intel，系统 `com.apple.ScreenSharing` 注册 `vnc://`，TCP 5900 未监听。没有更改系统共享/防火墙设置。

## 选择结论

1. RDP 继续以 IronRDP low-level connector/session 为首选，但不会直接使用其默认高层 TLS 入口，因为该入口默认接受无效证书。
2. Apple 先做安全类型探测。若 Apple 内置服务只提供认证后未加密的 RFB 流，ScreenBridge 不能把 `vnc-rs` type 30 作为安全内嵌连接；macOS 可提供系统 `vnc://` launcher，并在 UI 中标明由系统 Screen Sharing 托管。
3. 只有在真实 endpoint、证书/安全类型、首帧、输入、断线和错误凭据矩阵都通过后，才进入统一桌面 viewer adapter。移动端兼容协议不在首期范围。
