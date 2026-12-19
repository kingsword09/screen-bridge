# Windows GNU 当前源码交叉编译复核

观察时间：2026-12-14T19:39:36Z（上海时间 2026-12-15 03:39:36）。HEAD `abc37f2`，工作树含未提交改动。运行主机为 macOS arm64；Rust `1.100.1`、Zig `0.16.0`、LLVM `llvm-windres`。Windows GNU Rust target 已存在。

在 `/private/tmp` 的 `TemporaryDirectory` 中临时创建一次性 Zig CC/windres wrappers（自动清理），未改仓库构建配置、依赖或 SDK。以下两项均通过：

- `cargo +1.100.1 check -p screenbridge-rdp-connector --tests --target x86_64-pc-windows-gnu --locked --offline`
- `cargo +1.100.1 check -p screenbridge --tests --target x86_64-pc-windows-gnu --locked --offline`

第二项覆盖当前 Windows client、RDP candidate viewer、Win32 renderer/window 与测试源码编译。编译输出仍报告候选窗口和输入相关 dead-code warnings，显示产品工厂尚未接入该路径。

`cargo check --tests` 只做目标源码编译/类型检查；本轮没有链接或执行 Windows 测试二进制、生成安装包、使用 Windows 原生 runner 或连接 RDP endpoint。该证据不证明 Windows runtime/安装行为、CredSSP/NLA 互通、真实帧输入/显示或断线表现；真实 endpoint 与原生 Windows CI 仍 pending。
