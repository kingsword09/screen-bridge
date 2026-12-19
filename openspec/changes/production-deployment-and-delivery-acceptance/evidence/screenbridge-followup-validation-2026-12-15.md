# 2026-12-15 ScreenBridge 本机交付复验

采集时间：2026-12-14T17:16:53Z（2026-12-15 01:16:53 Asia/Shanghai）。范围是 ScreenBridge 当前 dirty worktree，branch `codex/self-hosted-connectivity`、HEAD `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`；此记录不是冻结发行候选或 CI run。

## 通过的本机检查

- RDP connector release tests：43/43 通过；`cargo +1.100.1 check --release -p screenbridge-rdp-connector --locked --offline` 和 `cargo fmt --manifest-path crates/rdp-connector/Cargo.toml -- --check` 通过。
- desktop viewer release tests：`cargo +1.100.1 test --release -p screenbridge --locked --offline` 29/29 通过，覆盖 connector viewer 状态/输入/脱敏和 fail-closed 产品 gate。
- release identity source tests 15/15、desktop artifact fixture tests 10/10、mobile artifact fixture tests 17/17 通过；`tools/release_identity.py --pretty` 返回 `configuration_valid` 且范围为 `source_configuration_only`。
- Android controller/agent Debug 单测任务 `testControllerDebugUnitTest` 与 `testAgentDebugUnitTest` 均完成，Gradle 报告 BUILD SUCCESSFUL、54 actionable tasks up-to-date；本轮复用了已有输出，没有重新执行测试用例，也没有启动设备或安装 APK。
- Windows GNU `cargo check --tests` 通过。当前环境没有 MinGW；使用一次性 Zig C compiler wrapper 将 Zig 0.16 不接受的 `x86_64-pc-windows-gnu` clang target 参数改写为 `x86_64-windows-gnu` 后完成 Rust/C 依赖交叉编译。该检查只编译测试代码，没有在 Windows 执行测试、链接安装包或连接真实 RDP endpoint；wrapper 已从 `/tmp` 删除。
- IronRDP source inventory 的 macOS arm64 315 package、Windows GNU 326 package 清单及对应 scope 均通过 `tools/rust_dependency_inventory.py verify`。两者明确为 partial source graph，不是最终二进制 SBOM、许可证批准或 provenance。
- 与当前 Cargo.lock 绑定的 RustSec 原始 JSON 哈希和锁文件 SHA-256 与验证记录相符；记录中为1099个依赖、0 vulnerability、10条 unmaintained、9条 unsound、0 suppression。此环境没有安装 `cargo-audit`，所以本轮没有产生新的 RustSec 扫描。
- `openspec validate --all --strict`：10/10 通过；`git diff --check` 通过。

## 仍未验收的发布门槛

当前 dirty worktree 未签名/冻结。没有通过本地检查推断 Windows 原生/MSVC 执行或打包、真实 Windows Pro/Server RDP 登录、生产 DNS/TLS 与公网 direct/relay、真实设备媒体与安装升级、签名者血缘、独立安全审阅或完整发布物组成。RDP 产品入口仍关闭。

全局未归档路线图仍为58/85项完成；五个活跃 change 合计27项未完成。公网 endpoint、可路由的真实兼容主机、发布签名/设备矩阵和非实现作者审阅者继续作为外部依赖保留。
