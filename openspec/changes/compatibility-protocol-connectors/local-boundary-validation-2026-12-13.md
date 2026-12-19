# Connector 本地安全与生命周期修复

## Scope

本记录归入 2026-12-13 工作快照，执行机实际 UTC 为 2026-12-12；不改动机器时钟或真实证据时间。本轮继续兼容协议实现，产品 RDP/Apple 入口仍关闭；本地 TLS 和 loopback stub 不替代受控 Windows/macOS endpoint 验收。

## RDP corrections

证书 pin 原回调只比较指纹，未核对 callback endpoint；现在同时精确匹配配置的 host:port 与合法 64 位十六进制 SHA-256。同一证书用于其他目标、端口或地址表示时必须重新确认。严格平台根证书、主机名、有效期与 TLS 握手签名检查保留；只有具体 endpoint 的显式证书确认能接受该次校验失败。

测试实际发现 IronRDP 默认把真实用户名放进 TLS 之前的 X.224 mstshash cookie。本方改为固定 ScreenBridge 路由标记；本地 TCP 请求检查确认不包含用户名或密码。用户名、域和密码仅在后续 TLS/CredSSP 路径使用；未修改 IronRDP 或系统服务。

下游 TLS helper 会创建响应 SSLKEYLOGFILE 的 KeyLogFile。本方改为自有明确配置：系统根证书 + 标准 WebPKI verifier、endpoint 确认 callback、标准 TLS 1.2/1.3 签名验证、禁用会话恢复与 NoKeyLog，完全不构造 KeyLogFile。子进程在继承该环境变量时运行真实配置构造，验证连空日志文件也不会创建；不是仅删除 PoC 环境项来掩盖库路径。

完整 TCP/安全协商/TLS/CredSSP 握手现在有 30 秒时限，并在 Close、输入拥有者消失或观看端事件接收者关闭时取消。认证前键鼠输入丢弃，不在认证后重放。活动会话的每个异步等待外也监听取消，因此堵塞的事件发送或网络写入不会阻止退出。

PoC 使用拥有任务的 guard，未被首次轮询的观察 future 被丢弃也会取消 transport。所有异常早退取消并等待任务释放；正常关闭最多等待两秒后取消。PoC 在多线程 runtime 创建前消费并移除继承凭据环境项；本方密码缓冲尽力清零，但不声称启动器或 IronRDP/SSPI 内部所有普通字符串副本均物理擦除。

## Shared connector adapter candidate

新增 `RdpDesktopConnector` 候选实现共享 `DesktopConnector` trait，不修改 v3 `Client`。单次连接凭据被消费进本次 Zeroizing 配置；worker 使用 current-thread runtime 和可取消任务；connector 不缓存凭据用于 reconnect。仅支持 DirectEndpoint；PreferRelay 保持原协议 unsupported。

RDP 帧从 32-bit RGB 像素映射为 RGBA8 并给出 stride；capture timestamp 固定为 0（unknown），不伪造采集时间。当前只暴露协商到的单显示器；视频与鼠标/键盘能力根据 Connected 事件中服务端输入标志分别报告。状态/event 队列、输入队列、画面 slot 均有界；按键/滚轮组合无法整体入队时停止连接，避免丢释放事件。异步取消会取消 run_session future 并回收连接；同步证书决定回调不得阻塞 UI 线程，真实确认 UI 需异步预先完成或后续改为异步 API。

连接构造仍要求独立安全决定 callback，且 `require_product_acceptance` 固定拒绝。此同步callback不得等待UI确认；真实产品证书确认需要异步预确认或独立设计。candidate没有接入 viewer factory，所以没有用户可见的RDP会话入口。

本轮在共享core中补充 `ConnectorPixelFormat::Rgba8` 和明确stride字段，RDP `Connected` 事件携带服务器实际协商的输入标志；run_session及adapter两个输入通道均有界，入口队列满即失败关闭。adapter为独立 `screenbridge-rdp-connector` crate，实现DesktopConnector trait、event映射、latest-frame slot及worker取消/回收，不接触ScreenBridge v3 PAKE或ICE/TURN。六项fake-backend测试通过，但它们只验证候选桥接合同；真实Windows RDP和双桌面viewer首帧/缩放/input尚未验证。

RDP crate合计40项本地测试：library20、PoC6、安全策略6、结构化诊断8。macOS target许可证图334包、Windows MSVC目标345包有permissive SPDX选项；数目包含connector共享core依赖与dev-only `rcgen`。完整workspace release check通过；独立 RDP Windows MSVC crate check 仍被本机C `assert.h`/SDK缺失阻断，不能以core Windows检查替代。

适配器当前没有桌面 viewer 工厂/UI 入口、Mac/Windows 真实 host 互通、证书确认界面或动态显示器重配。六项 fake-backend 测试只验证本地 frame/input/state/resource bridge；3.1 保留真实 endpoint 验收门槛。

## Apple candidate

core 新增 AppleSystemViewerPlan：只接受严格验证的裸主机/IP 和端口，生成无凭据的 vnc URL，IPv6 明确加括号；不接收账户或密码、不调用 URL handler、进程或网络。仅 macOS 候选，ScreenBridge relay 请求被拒绝。

AppleExternalLaunchState 与 ConnectorState 独立；系统接收外部打开请求不等于已认证或画面已连接。产品启动门仍固定返回 EndpointSecurityValidationPending，真实安全类型和生命周期验收前不能执行或启用。

## Validation

- RDP 40 项通过：lib 20（其中6项 adapter）、PoC 6、安全策略 6、诊断 8。真实本地 TLS 验证正确 endpoint pin 成功、其他 endpoint 同证书拒绝、未确认自签证书拒绝；TLS 服务端成功计数为 1/3。无真实 RDP 账户或画面。
- 完整 `screenbridge` client 的 connector viewer pump 定向 release 测试 9 项通过：fail-closed 产品 gate、RGBA frame bound/latest-frame slot、当前能力检查、焦点丢失释放按键/按钮、能力撤销终止、输入队列溢出、worker join/disconnect teardown 和未连接视频拒绝均通过。该测试只使用 fake connector，不启动产品入口、不连接真实服务。
- 真实 loopback TCP 握手挂起时 Close 释放连接并使对端观察 EOF；其余资源 guard、满事件队列、owner 取消、超时与未轮询 future 测试分别验证退出路径。
- Core 115、UI 20 项通过，1 项既有网络检查忽略；Apple 候选 4 项覆盖地址注入、IPv6、平台/路径、门控与状态区分；workspace release check 通过。
- 许可证解析检查：macOS 334、Windows MSVC 345 个包具有 permissive SPDX 选项，包含本轮新增直接 TLS 依赖和 dev 测试依赖；不构成许可全文审阅或独立审计。

## Environment gates

已登记 BFS-windows 的 TCP 22 可达，Rex SSH 认证失败，本机 ssh-agent 无身份；TCP 3389 两秒检查超时，不能据此断言系统版本或防火墙原因。历史 Apple endpoint TCP 5900 同样超时；未提供凭据、未尝试认证或采集桌面。

server-node 的 SSH 通道有响应，但远端 Rex 不可用；本机部署目录没有 operator .env、TURN 证书/私钥。没有安装软件、部署服务或改变网络。iOS Development 身份及匹配 ScreenBridge App/Extension profile 仍为零。真实 endpoint、签名设备和公网验收保持 pending；本轮任务计数不变。

## Framebuffer allocation bound

独立代码复核发现服务端协商尺寸可能在适配器检查前触发底层画面分配。run_session现于Connected通知和DecodedImage构造前验证宽高非零、RGBA总大小不超过64MiB；请求尺寸也先校验。adapter复用同一上限。新增测试覆盖零尺寸、u16最大尺寸、4096×4096边界与超一行，完整RDP测试合计40项通过。本地检查不替代真实服务端互通。

## Windows GNU target cross-check

本机虽没有 MSVC SDK/C headers，仍预装 Zig0.16.0、LLVM22.1.7和 Rust1.100.1。为检查候选 Windows 代码，向 Rust1.100.1添加 `x86_64-pc-windows-gnu` 标准库 target，并在 `/private/tmp` 创建一次性 CC、windres wrappers；未改仓库依赖、Windows 产品构建脚本或系统 SDK。定向命令如下：

~~~sh
rustup target add x86_64-pc-windows-gnu --toolchain 1.100.1
mkdir -p /private/tmp/screenbridge-zig-tools
cat > /private/tmp/screenbridge-zig-x86_64-windows-gnu-cc <<'EOF'
#!/usr/bin/env python3
import os, sys
args = [arg for arg in sys.argv[1:] if arg != "--target=x86_64-pc-windows-gnu"]
os.execv("/opt/homebrew/bin/zig", ["zig", "cc", "-target", "x86_64-windows-gnu", *args])
EOF
cat > /private/tmp/screenbridge-zig-tools/x86_64-w64-mingw32-windres <<'EOF'
#!/bin/sh
exec /opt/homebrew/opt/llvm/bin/llvm-windres "$@"
EOF
chmod 700 /private/tmp/screenbridge-zig-x86_64-windows-gnu-cc /private/tmp/screenbridge-zig-tools/x86_64-w64-mingw32-windres

env -u CPPFLAGS CC_x86_64_pc_windows_gnu=/private/tmp/screenbridge-zig-x86_64-windows-gnu-cc \
  AR_x86_64_pc_windows_gnu=/opt/homebrew/opt/llvm/bin/llvm-ar ZLIB_NO_PKG_CONFIG=1 \
  cargo +1.100.1 check -p screenbridge-rdp-connector --target x86_64-pc-windows-gnu --locked --offline

PATH=/private/tmp/screenbridge-zig-tools:$PATH env -u CPPFLAGS \
  CC_x86_64_pc_windows_gnu=/private/tmp/screenbridge-zig-x86_64-windows-gnu-cc \
  AR_x86_64_pc_windows_gnu=/opt/homebrew/opt/llvm/bin/llvm-ar ZLIB_NO_PKG_CONFIG=1 \
  cargo +1.100.1 check -p screenbridge-ui --target x86_64-pc-windows-gnu --locked --offline

PATH=/private/tmp/screenbridge-zig-tools:$PATH env -u CPPFLAGS \
  CC_x86_64_pc_windows_gnu=/private/tmp/screenbridge-zig-x86_64-windows-gnu-cc \
  AR_x86_64_pc_windows_gnu=/opt/homebrew/opt/llvm/bin/llvm-ar ZLIB_NO_PKG_CONFIG=1 \
  cargo +1.100.1 check -p screenbridge --target x86_64-pc-windows-gnu --locked --offline
~~~

三项均通过。完整client target包含Windows renderer/window与connector viewer源文件，但输出 dead-code warnings，说明这些候选尚未接入产品工厂。随后对RDP crate运行 Windows GNU `cargo test --no-run`：Rust test source 与C源均编译，但链接阶段因缺 MinGW import libraries（`windows.0.52.0`、`synchronization`、`msvcrt`）而失败，未生成可运行测试 exe。`check` 不是链接/运行，不验证Windows安装包、MSVC ABI、签名、真实RDP endpoint或UI运行；MSVC check仍缺少 `assert.h`/SDK，产品及真实endpoint验收保持pending。

## 2026-12-14 macOS connector viewer 当前源码复验

在同一 dirty worktree 对实际候选 AppKit viewer 运行 `tools/test-connector-viewer.sh`：通过74项 CALayer/CGImage synthetic fixture；`swiftc -parse` 覆盖 ConnectorViewerWindow、ConnectorViewerFFI 与现有 Mac input/viewer 入口；`swift build --package-path host --product ScreenBridgeMac` 编译归档成功；`cargo +1.100.1 test --release -p screenbridge --locked --offline` 的 desktop client 测试29/29通过。

fixture 只检查测试进程自己的合成窗口与状态注入，不启动 ScreenBridge host、不录屏、不访问网络或兼容 endpoint，也未验证键盘 scancode 映射、物理显示呈现、真实 RDP 帧/input 或产品工厂接线。产品 connector gate 仍 fail closed；3.1/3.3 继续需要真实兼容 endpoint 与 Windows 原生测试。
