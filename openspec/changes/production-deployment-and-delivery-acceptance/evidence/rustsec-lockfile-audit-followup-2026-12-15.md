# 2026-12-15 当前 Cargo.lock 的 RustSec 复扫

采集时间：2026-12-14T17:36:37Z（2026-12-15 01:36:37 Asia/Shanghai）。使用临时 root 安装的 `cargo-audit 0.23.0` 扫描 ScreenBridge 当前 dirty worktree 的 `Cargo.lock`；没有修改 manifest 或锁文件。完整 JSON 见[机器报告](rustsec-lockfile-audit-followup-2026-12-15.json)。

| 项目 | 结果 |
|---|---|
| Cargo.lock SHA-256 | `7cb7027e46b9c7f7e7c66f7101deb54a0decb074d76ccebb737a301aa856a437` |
| cargo-audit 二进制 SHA-256 | `b5fe8304c036af7ed044fc5746c4a68b0b33dfbb80a6ab9bb13e2640f086f750` |
| RustSec advisory database commit | `65a1036c9f9dd0462391d097dc7c0933d33e7e65` |
| 锁定依赖 | 1099 |
| Vulnerability / unmaintained / unsound / yanked | 0 / 10 / 9 / 0 |
| Suppressed advisories | 0 |
| 原始 JSON SHA-256 | `2e31bd3da081242395f9e96c3e4a99827aacfa0f72ead8fe4d3bee2cd3052730` |

与 IronRDP 0.13/RSA 修复候选报告绑定的 Cargo.lock SHA 与原始扫描 JSON SHA 完全相同；当前锁图仍解析 `rsa 0.10.0`，`RUSTSEC-2023-0071` 不在 vulnerability findings 中。19条 informational unmaintained/unsound findings 仍需独立审阅者按 target、feature、最终产物路径分析；本扫描不证明二进制组成、运行时可达性、许可证批准或风险接受。RDP 产品 gate、非作者安全审阅与 production 5.2 继续 pending。
