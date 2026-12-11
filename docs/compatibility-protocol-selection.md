# 桌面兼容协议选择记录

这份记录对应 `compatibility-protocol-connectors` change 的 PoC 阶段。它区分“协议如何控制桌面”和“网络如何到达服务端”；RDP/Apple Screen Sharing 当前没有 ScreenBridge peer，因此不能直接复用 ScreenBridge ICE/TURN。

## 当前证据

| 协议 | 依赖/许可证 | 当前本地验证 | 允许进入产品的安全基线 | 尚缺证据 |
|---|---|---|---|---|
| Windows RDP | IronRDP 0.12/0.13 low-level 子 crate，MIT OR Apache-2.0；workspace 要求 Rust 1.94 | `screenbridge-rdp-connector` 可编译；5 个安全/input 集成测试和 1 个凭据移交单测覆盖 CredSSP/NLA、legacy 拒绝、证书策略及 Set-1 输入映射 | 首期选 IronRDP 内嵌候选；只允许 CredSSP/NLA、TLS strict 平台根证书或 endpoint-scoped pin；关闭 Standard RDP/TLS-only；凭据只交给 connector 并清空配置副本。通过真实 endpoint 验收前不启用产品入口 | 用户确认有 Windows Pro/Server 电脑，但它在远程网络；尚无 endpoint 地址/路由，首帧、输入、错误密码、证书拒绝、断线未实测 |
| Apple Screen Sharing / RFB | `vnc-rs` 0.6.1 为 MIT OR Apache-2.0；LibVNCClient 为 GPL-2.0-or-later，默认不纳入发行 | 受控 `192.168.1.102:5900` 返回 Apple `RFB 003.889`，安全类型 30/33/35/36，不含 VNCAuth type 2。用户随后通过 macOS `com.apple.ScreenSharing` 的 `vnc://` 入口成功连接；尚未确认实际协商类型，也未读取会话载荷。 | 当前选择 macOS 原生 Screen Sharing app 作为唯一 Apple 连接路径，并明确标注由系统托管、ScreenBridge 未验证会话加密。嵌入式 RFB 默认关闭；只有证明认证后 framebuffer/input 全程加密的类型才允许启用。 | 仍需验证 type 33/35/36 的全会话保护、原生 viewer 实际协商类型及锁屏/断线行为；VNC compatibility-password 配置和错误凭据也未覆盖 |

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

- 当前可用 target 证据：用户确认有一台远程 Windows 电脑，但它不在控制端局域网；尚无 endpoint 地址/网络路由信息，未运行 RDP PoC。Windows GNU 交叉构建也缺 `x86_64-w64-mingw32-gcc`。macOS target Rust check 可执行，但不能替代 Windows RDP endpoint 互通。
- Apple endpoint：局域网 `kingswords-MacBook-Air.local` (`192.168.1.102`) 的 TCP 5900 已开启。先做了无凭据 RFB security-list probe；用户之后通过 macOS 13.7.8 Intel 控制端的系统 `com.apple.ScreenSharing` `vnc://` handler 登录并确认连接。`lsof` 只证明 TCP 会话已建立；本机系统日志没有报告协商的 RFB 类型，当前用户没有 packet-capture 权限，因此没有检查认证后 framebuffer/input 载荷，也未记录凭据或桌面内容。

## 选择结论

1. RDP 选择 IronRDP low-level connector/session 作为内嵌实现候选；不采用其默认高层 TLS 入口，因为该入口默认接受无效证书。真实 Windows endpoint 验收前，不向用户开放连接入口。
2. Apple 当前只选择 macOS 原生 `vnc://` launcher，并标注系统托管且 ScreenBridge 未验证安全模式。嵌入式 `vnc-rs` type 30 不可用；其他 Apple 类型通过全会话加密验证前也不可用。
3. RDP 和 Apple 首期都要求 endpoint 可由当前网络直接到达（包括用户配置的 VPN/路由）；没有参与会合的目标端 gateway 时，ScreenBridge ICE/TURN 显示 unsupported，不自动切协议或改路由。
4. 统一桌面 viewer adapter 的 connector 启用仍受任务 1.1/1.2 的真实 endpoint、首帧、输入、断线和错误凭据验收门控。移动端兼容协议不在首期范围。
