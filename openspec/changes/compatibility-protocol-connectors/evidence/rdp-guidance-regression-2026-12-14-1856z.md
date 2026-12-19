# RDP 故障说明与本机回归

记录时间：2026-12-14T18:56Z（上海时间 2026-12-15 02:56）  
源码 HEAD：`abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`；工作树含未提交改动。  
运行环境：macOS，`rustc 1.102.0-nightly (fb83c26bd 2026-12-12)`。

## 本机结果

- `cargo test --release -p screenbridge-rdp-connector -p screenbridge-core -p screenbridge-ui`：Core 123 项通过；RDP connector 43 项通过；UI 21 项通过、1 项既有 live-update 测试 ignored。
- `cargo test --release -p screenbridge`：29 项通过。包含固定脱敏 RDP 诊断跨 worker teardown 保留、connector 默认 fail-closed、能力字段隔离和凭据输入边界测试。
- RDP 指南 [rdp-connection-help.md](../../../../docs/rdp-connection-help.md) 覆盖 Windows Home、服务/端口拒绝与超时、CredSSP/NLA、账户拒绝和未获信任证书；明确未接入 ScreenBridge 文件、剪贴板、隐私屏及 ICE/TURN 功能。

## 验收边界

这些是当前 macOS 主机上的 release 测试及 loopback/协议 stub 回归，不证明 Windows 原生 UI/runtime。此前 Windows GNU `cargo check --tests` 只编译测试代码，没有执行 Windows 测试。此轮没有连接 RDP endpoint 或提交用户凭据；RDP 产品入口仍关闭。Windows 原生 runner、真实 Windows Home/服务状态和受控 RDP endpoint 仍缺，因此 OpenSpec 3.3 保持 pending。
