# Windows GNU 当前源码交叉检查跟进

观察时间：2026-12-14T23:24Z（上海时间 2026-12-15 07:24）。源码 HEAD `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`，工作树含未提交改动。

本机直接执行 `cargo check --tests --target x86_64-pc-windows-gnu` 会因缺少 `x86_64-w64-mingw32-gcc` 失败；按既有边界记录，使用一次性 Zig/LLVM CC 与 windres wrappers 重跑，wrapper 在命令结束后清理：

- `screenbridge-rdp-connector`：exit 0。
- `screenbridge-ui`：exit 0。
- 完整 `screenbridge` client：exit 0；保留 12 个 dead-code/候选路径 warnings。

工具链：Rust 1.100.1、Zig 0.16.0、LLVM windres；`x86_64-pc-windows-gnu` target 已安装。验证只编译当前 Windows 源码和测试源，未链接/执行 Windows 测试二进制、未生成安装包、未运行 Windows UI、未登录 RDP endpoint。MSVC SDK、Windows 原生 runner、真实 RDP 认证/首帧/input/disconnect 仍 pending。

源码/依赖哈希：`client/src/main.rs` `0fe8c052220d387f433c1375167eb7abd895ecd67569669fdab5eb05a3a82ae2`；`client/src/win/window.rs` `9bf63fb90b223460b96caabf378526c0b7dcab4293fef4b5889acb5f3ffb70b0`；`client/src/win/connector_window.rs` `1250bc44cde4df42145a6c455c362d0cd2d1ec3d5a09fa6dd9bb53b7f7c78cb6`；`client/src/win/connector_renderer.rs` `7bf0b70d10e8a7a3c03671bc5999fe089b881f0a722766142530f1e5cda868ef`；`crates/rdp-connector/src/lib.rs` `f56f8c8a0c9fa36149b5e509d1740e1515b9f1f43f4be2639cde27367e9c33c1`；`crates/ui/src/view.rs` `e2713bbc6d4ffc471d518e6758df1f4c782e1aeeb4fa0827e83593263b372ec4`；`Cargo.lock` `7cb7027e46b9c7f7e7c66f7101deb54a0decb074d76ccebb737a301aa856a437`。
