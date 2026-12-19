# IronRDP 0.13/RSA advisory 修复候选验证（2026-12-14）

本记录更新 15:26Z 的初步兼容性判断。先前的 0.13.0 失败是因为旧锁图把 `ironrdp-pdu` 留在 0.11.0；随后发现并使用已发布的 0.11.1 后，connector 与其 PDU API 匹配。该更正绑定当前 dirty HEAD `abc37f2`，不是签名发布候选。

## 依赖与实现变化

`crates/rdp-connector` 已更新到 IronRDP connector/async/tokio 0.13 系列、`ironrdp-pdu 0.11.1`、session 0.14.1 和 graphics 0.11.2。传递安全栈解析为 `picky 7.0.0-rc.31`、`sspi 0.24.0`、`winscard 0.5.0` 与稳定 `rsa 0.10.0`。

API 适配保持既有 viewer 能力边界：`drawing_orders=false`，继续接收现有 bitmap/frame 路径；音频明确 `Disabled`；RDP client version 使用此前的 `V5_PLUS`。没有宣称支持此前 viewer 不渲染的 drawing orders，也没有启用音频或扩展 RDP 图形通道。已弃用的兼容 `enable_audio_playback` 字段仍按新 `Config` 结构提供 false 值，显式 `audio_playback_mode=Disabled` 为权威值。

## 验证结果

- `cargo +1.100.1 test --release -p screenbridge-rdp-connector --locked --offline`：**43 通过、0 失败、0 ignored**（库20、PoC8、安全策略6、诊断9）。
- `cargo +1.100.1 check --release -p screenbridge-rdp-connector --locked --offline`：通过。
- Windows GNU `cargo +1.100.1 check -p screenbridge-rdp-connector --tests --target x86_64-pc-windows-gnu --locked --offline`：通过；这是 Zig/LLVM cross-target 类型与测试源码编译，**没有在 Windows 上运行测试**，也不是 MSVC installer 或原生 Windows endpoint 验收。
- `cargo fmt --manifest-path crates/rdp-connector/Cargo.toml -- --check` 与 `git diff --check`：通过。
- 新锁文件 RustSec 扫描：cargo-audit 0.23.0，数据库 commit `65a1036c9f9dd0462391d097dc7c0933d33e7e65`；1099 个依赖、**0 vulnerability**、10 条 unmaintained、9 条 unsound，advisory suppression 为空。Marvin RSA `RUSTSEC-2023-0071` 已不在当前锁图 findings。19 条 informational findings 仍需按 target/feature/产品图由独立审阅处理。
- 为当前 lock/source graph 生成 macOS arm64 315 包、Windows GNU 326 包 SPDX 2.3 + scope 清单，并各自通过 integrity verify。均为 partial Rust source inventory，不是二进制 SBOM、许可证批准或 provenance 证明。

命令输出保存在 [`rdp-ironrdp-013-validation-2026-12-14.log`](rdp-ironrdp-013-validation-2026-12-14.log)，完整 cargo-audit JSON 见 [`rustsec-lockfile-audit-ironrdp-013-followup-2026-12-14.json`](rustsec-lockfile-audit-ironrdp-013-followup-2026-12-14.json)。crates.io API、依赖响应与 crate archive SHA、当前 lock/manifest/source SHA 及工具哈希见[机器证据](rdp-ironrdp-013-rsa-fix-validation-2026-12-14.json)。

## 产品 gate 与未完成工作

RSA vulnerability 已从当前 connector candidate lock graph 修复；这消除了该一条锁文件漏洞，但没有开放 RDP 产品入口。没有受控 Windows Pro/Server endpoint 地址和成功 session，故 CredSSP/NLA 登录、真实 TLS 证书确认、首帧、输入、断线及失败凭据验收仍未完成；没有 Windows 原生 runner、MSVC 打包或独立安全审阅。RDP 1.1/3.1 真实 endpoint 门、5.2 跨平台 endpoint/CI 汇总和 production 5.2 独立审阅仍 pending。

RDP 产品入口继续关闭。下一步可在取得 endpoint 后按安全协议完成实机验收；不得用本地 TLS fixture、loopback 或 GNU cross-check 代替。独立安全审阅仍须复查新的 19 条维护/unsound findings、目标依赖图、实际打包关系、许可证来源与新 API 的能力边界。
