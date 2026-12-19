# 桌面兼容协议选择记录

这份记录对应 `compatibility-protocol-connectors` change 的 PoC 阶段。它区分“协议如何控制桌面”和“网络如何到达服务端”；RDP/Apple Screen Sharing 当前没有 ScreenBridge peer，因此不能直接复用 ScreenBridge ICE/TURN。

服务端准备、认证数据流和当前产品支持矩阵见 [桌面兼容协议连接指南](compatibility-connection-guide.md)。

## 当前证据

| 协议 | 依赖/许可证 | 当前本地验证 | 允许进入产品的安全基线 | 尚缺证据 |
|---|---|---|---|---|
| Windows RDP | 当前 dirty 候选锁定 IronRDP connector 0.13.0 / PDU 0.11.1 / session 0.14.1 / async+tokio 0.13，MIT OR Apache-2.0；workspace 要求 Rust 1.94 | release tests 43/43、release check、Windows GNU `cargo check --tests` 和 lock-bound macOS/Windows GNU source inventory 通过；Windows GNU 仅交叉编译测试源。新锁图 RustSec vulnerability=0；10条 unmaintained/9条 unsound 保留待审 | 首期仍为 disabled 内嵌候选；只允许 CredSSP/NLA、TLS strict 平台根证书或 endpoint-scoped pin；关闭 Standard RDP/TLS-only；保留 bitmap-only 显示、drawing orders/audio/EGFX 不启用。通过真实 endpoint 和独立安全审阅前不开放产品入口 | 用户确认有 Windows Pro/Server 电脑，但它在远程网络；尚无 endpoint 地址/路由，首帧、输入、错误密码、证书拒绝、断线未实测；MSVC/native Windows packaging 未运行 |
| Apple Screen Sharing / RFB | `vnc-rs` 0.6.1 为 MIT OR Apache-2.0；LibVNCClient 为 GPL-2.0-or-later，默认不纳入发行 | 受控 `192.168.1.102:5900` 曾返回 Apple `RFB 003.889`，安全类型 30/33/35/36，不含 VNCAuth type 2。用户通过 macOS `com.apple.ScreenSharing` 的 `vnc://` 入口成功连接，但未确认实际协商类型或读取会话载荷；当前 endpoint 不可达。macOS UI 已增加独立、显式的系统 viewer 交接，不会创建 ScreenBridge connector 会话。 | 系统 viewer 交接不含账号/密码，只交给固定 bundle ID `com.apple.ScreenSharing` 一个经 host/port 校验的 URL；界面标注系统托管且连接/安全未由 ScreenBridge 验证，系统请求成功不会标记 Connected。内嵌 RFB 默认关闭；只有证明认证后 framebuffer/input 全程加密的类型才允许启用。 | 仍需复验 type 33/35/36 的全会话保护、原生 viewer 实际协商类型及锁屏/断线行为；VNC compatibility-password 配置和错误凭据也未覆盖。当前系统 app 交接尚未在目标设备上执行/验证，4.1仍pending |

## RDP PoC 构建信息

- crate：`crates/rdp-connector`
- Rust：本机 `rustc 1.100.1`；当前 IronRDP 0.13 系列与其配套 PDU/session metadata 的 MSRV 为 Rust 1.94，`screenbridge-rdp-connector` 已显式声明 `rust-version = "1.94"`。
- 主要依赖：`ironrdp-connector`、`ironrdp-session`、`ironrdp-pdu`、`ironrdp-async`、`ironrdp-tokio`、`ironrdp-tls`，均 MIT OR Apache-2.0；当前候选 source inventory 为 macOS arm64 315 包、Windows GNU 326 包，均通过完整性复验并声明 SPDX permissive license，未发现 GPL 依赖。它们仅覆盖 Rust source dependency graph，不是 Windows/MSVC 发布二进制 SBOM、许可证批准或 provenance 证明。
- 验证命令：

  ```sh
  cargo test -p screenbridge-rdp-connector
  cargo tree -p screenbridge-rdp-connector --depth 1
  python3 tools/check-rdp-licenses.py --target x86_64-pc-windows-gnu
  python3 tools/check-rdp-licenses.py --target x86_64-apple-darwin
  ```

- 独立 PoC 的 host、username、domain、port、证书 pin 和帧输出路径仍由对应 `SCREENBRIDGE_RDP_POC_*` 环境项配置；密码改由重定向的非 TTY stdin 输入，4096 字节上限，拒绝 TTY、空值、非 UTF-8、超长值及旧密码环境项。程序在创建 runtime 前读取凭据，并用 `Zeroizing` 清理读取缓冲和 connector 配置中的密码；这不保护上游凭据提供器、管道创建者、shell 历史或进程外部副本，因此仍须经本地受控输入流程提供，不得内联到命令、终端记录或聊天。命令先试 CredSSP/NLA、TLS 和服务器证书；证书不在系统信任库时，只接受用户通过目标专属 SHA-256 pin 明确确认的证书。测试代码把密码移入 IronRDP connector，并将原配置副本清空。先通过本地安全流程设置非密码项，再让受控凭据提供器把密码写入 PoC 的 stdin，最后执行：

  ```sh
  cargo run -p screenbridge-rdp-connector --bin rdp-poc
  ```

  旧密码环境变量会被移除并拒绝；不要在交互式终端直接输入密码，stdin 必须由非 TTY 的受控来源重定向。

  不设置 `SCREENBRIDGE_RDP_POC_CERT_SHA256` 时，证书确认 callback 会拒绝未知证书，并只打印 SHA-256 指纹；这不是“允许所有证书”的开发后门。

  可选设置 `SCREENBRIDGE_RDP_POC_FRAME_OUT=/private/tmp/rdp-frame.ppm` 将首帧保存为 PPM；默认不保存画面。只有明确允许保存且测试画面不含敏感内容时才设置此选项，不把生成的桌面画面附入日志或仓库。

- 当前可用 target 证据：用户确认有一台远程 Windows 电脑，但它不在控制端局域网；尚无 endpoint 地址/网络路由信息，未运行 RDP PoC。Windows GNU 交叉构建也缺 `x86_64-w64-mingw32-gcc`。macOS target Rust check 可执行，但不能替代 Windows RDP endpoint 互通。
- Apple endpoint：局域网 `kingswords-MacBook-Air.local` (`192.168.1.102`) 的 TCP 5900 已开启。先做了无凭据 RFB security-list probe；用户之后通过 macOS 13.7.8 Intel 控制端的系统 `com.apple.ScreenSharing` `vnc://` handler 登录并确认连接。`lsof` 只证明 TCP 会话已建立；本机系统日志没有报告协商的 RFB 类型，当前用户没有 packet-capture 权限，因此没有检查认证后 framebuffer/input 载荷，也未记录凭据或桌面内容。

## 选择结论

1. RDP 选择 IronRDP low-level connector/session 作为内嵌实现候选；不采用其默认高层 TLS 入口，因为该入口默认接受无效证书。真实 Windows endpoint 验收前，不向用户开放连接入口。
2. Apple 内嵌方案仍未选择。macOS 提供单独的用户触发系统 viewer 交接；它传递无凭据 host/port URL，状态仅报告 LaunchServices 请求是否被接受，必须标注系统托管且 ScreenBridge 未验证安全模式。该交接不等于 ScreenBridge connector 或安全验收。嵌入式 `vnc-rs` type 30 不可用；其他 Apple 类型通过全会话加密验证前也不可用。
3. RDP 和 Apple 首期都要求 endpoint 可由当前网络直接到达（包括用户配置的 VPN/路由）；没有参与会合的目标端 gateway 时，ScreenBridge ICE/TURN 显示 unsupported，不自动切协议或改路由。
4. 统一桌面 viewer adapter 的 connector 启用仍受任务 1.1/1.2 的真实 endpoint、首帧、输入、断线和错误凭据验收门控。移动端兼容协议不在首期范围。
