# Tasks

## 1. IronRDP 服务端骨架与 TLS 身份

- [x] 1.1 新增 macOS-only RDP server 模块并使用 IronRDP server 0.14.0 的受限 feature 集；保留现有 0.13 client 依赖与行为，验证 `cargo check -p screenbridge` 和依赖树没有非预期的 RDP 客户端升级。`cargo check -p screenbridge` 通过；`cargo tree` 确认新服务端 0.14.0 与原客户端 0.13.0 并存、服务 crate 依赖仅声明在 `cfg(target_os = "macos")` 下。
- [x] 1.2 实现持久 TLS identity 生成/读取、SHA-256 指纹报告、私有目录/文件权限和不启用 ambient key logging 的 rustls acceptor；用自签证书/权限测试验证身份稳定、无 `SSLKEYLOGFILE` 输出且坏证书材料 fail closed。`cargo test -p screenbridge-macos-rdp-server` 5/5 通过：身份稳定、目录/私钥权限、半成品/损坏 key 拒绝、`NoKeyLog` 和带 `SSLKEYLOGFILE` 子进程检查均验证通过。

## 2. macOS 桌面采集与输入适配

- [x] 2.1 在 ScreenBridgeMac 增加仅供已认证 RDP 会话使用的主显示器 ScreenCaptureKit adapter，使用有界 latest-frame 缓冲并限制尺寸/FPS；添加 BGRA stride、尺寸上限、队列替换、权限缺失和停止释放的自动化测试，并通过 Swift build。`swift build --package-path host --target ScreenBridgeMac` 通过；`bash tools/test-mac-rdp-host.sh` 的独立夹具覆盖 BGRA stride、尺寸/授权策略、latest-frame 替换与停止后清理；采集停止会使启动 generation 失效并阻止旧回调再发布帧。
- [x] 2.2 增加 RDP 键鼠到现有 Quartz 注入器的受限映射，要求 Screen Recording、Accessibility 和 Post Events 权限，并在 disconnect/stop 时释放所有按键和鼠标按钮；用映射/释放 fixture 测试和 Mac host build 验证。`RdpDesktopSession` 将 IronRDP 扫描码、Unicode、绝对/相对鼠标、滚轮映射到现有 `InputInjector`，`stop` 在解锁后停止 ScreenCaptureKit 以避免回调死锁；`bash tools/test-mac-rdp-host.sh` 的 5 项夹具覆盖扩展码、重复键、按钮边界、坐标边界和释放状态；`swift build --package-path host --target ScreenBridgeMac` 通过。

## 3. NLA 桌面服务与连接生命周期

- [ ] 3.1 实现 TLS+CredSSP/NLA-only listener、独立临时凭据验证、loopback 默认绑定及显式 interface bind 参数，禁止 legacy/Standard Security；通过 IronRDP loopback 正反例验证有效认证、错误凭据拒绝、NLA 降级拒绝和 no-keylog。`RdpHost` 使用 Hybrid/NLA、独立 `ExactMatchCredentialValidator`、`ConnectionPolicy::Reject` 和无静态/动态重定向 factory；macOS 控制面默认 `127.0.0.1:3389`，LAN 只接受明确的私网 IPv4；TLS identity 使用 `NoKeyLog`。服务端 TLS/身份测试 6/6 通过。真实 Windows 协议互操作仍由 5.2 独立验收。
- [ ] 3.2 实现单客户端 Reject 策略、认证后启动桌面采集、bitmap 更新、输入转发和 stop/disconnect 清理；用 fake desktop 和 loopback session 验证首帧、帧背压、输入边界、第二客户端拒绝与资源释放。`RdpDisplay` 只在桌面阶段启动 backend，`RdpUpdates` 只消费 latest frame，bitmap 使用有界 BGRA buffer，输入由 `RdpInput` 转发，`RdpLifecycle` 在断开时释放 backend；服务 crate fake backend 生命周期测试通过，frame store 和 input policy fixture 通过。
- [ ] 3.3 不注册 RAIL、EGFX、clipboard、audio 或 drive channel，并为连接 capability/error 状态提供脱敏诊断；通过协议能力测试确认请求不被误报为已支持，并补充 RDP 服务操作说明。`RdpHost` 未注册这些 channel/factory，display control 也关闭；错误信息只报告权限、listener、桌面捕获和验证失败原因，不包含凭据；操作边界记录在 `docs/rdp-macos-host.md`。

## 4. ScreenBridge Mac host 控制面

- [ ] 4.1 将 RDP host 状态接入 macOS「本机」页面，提供独立凭据输入、loopback/LAN 绑定选择、LAN 暴露确认、证书指纹、权限状态和立即停止操作；验证关闭后启动、LAN 二次确认、凭据不落入 ScreenBridge 配置/日志及状态文案测试。`crates/ui` 增加独立 RDP 状态、临时凭据输入、LAN 开关/IPv4 输入、TLS 指纹和立即停止；停止时清空 UI 输入并释放 native backend，凭据不写入 `Config`。

## 5. 构建矩阵与真实 Windows 验收

- [ ] 5.1 运行 Rust/Swift/macOS product tests、供应链/license 检查、`openspec validate --all --strict` 和 `git diff --check`；保留 CI artifact/run 与当前源码 SHA 绑定，确认 Windows RDP client candidate、LAN v3 和现有 ScreenBridge host tests 不回归。
- [ ] 5.2 使用真实 Windows 10/11 `mstsc.exe` 连接已授权的 Mac ScreenBridge RDP host，核对服务器证书指纹并实测 NLA、真实画面首帧、键鼠输入、错误凭据拒绝、第二客户端拒绝、停止/断线后资源释放；记录 OS/build、Mac app SHA、证书指纹、连接路径和失败边界，不用模拟器或协议 fixture 代替。

## Workflow follow-up

- 完成真实 Windows 验收和独立安全审阅后，再评估是否开放默认 UI、签名发布或新增 RemoteApp/EGFX 能力。
