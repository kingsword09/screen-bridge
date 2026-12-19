# Windows GNU 当前源码交叉检查

观察时间：2026-12-14T06:28Z。基线为 dirty worktree 的 HEAD `abc37f2`；结果只绑定本轮工作树源码，不是发布产物或 Windows 运行结果。

使用 Rust 1.100.1 的 `x86_64-pc-windows-gnu` target、Zig 0.16.0、LLVM 22.1.7，以及 `/private/tmp` 中已有的一次性 CC/windres wrappers。没有修改仓库构建脚本、依赖或 SDK。

通过以下两项测试源码交叉检查：

- `cargo +1.100.1 check -p screenbridge-rdp-connector --tests --target x86_64-pc-windows-gnu --locked --offline`
- `cargo +1.100.1 check -p screenbridge --tests --target x86_64-pc-windows-gnu --locked --offline`

后一项包含当前 Windows 桌面 client、connector viewer 与 renderer/window 候选源码。编译通过，但保留 dead-code warnings：候选窗口、输入泵仍未由产品工厂接入，RDP 产品 gate 继续 fail closed。

`cargo check --tests` 只进行目标类型检查和测试源码编译，没有链接或执行 Windows 测试二进制；本机仍缺 Windows 原生 runner/MSVC SDK 与 MinGW import libraries。此结果不证明 Windows package/runtime、签名、RDP endpoint 登录、首帧、输入或断线行为。真实 endpoint 与原生 runner 验收仍 pending。
