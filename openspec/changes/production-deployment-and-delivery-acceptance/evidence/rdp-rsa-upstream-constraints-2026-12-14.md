# RDP 候选 RSA advisory 上游依赖复核（2026-12-14）

2026-12-14T12:12:16Z 只读查询 crates.io 公共 crate 元数据，并与 RustSec 数据库 commit `9af89d8dc6de67777f9d58b78106c8add835ea2b` 中 `RUSTSEC-2023-0071` 的修复范围交叉核对。逐版本依赖约束和 API 响应 SHA-256 见[机器可读快照](rdp-rsa-upstream-constraints-2026-12-14.json)。未更改 Cargo manifest/lockfile，未 suppression advisory。

**当前 IronRDP 发布链仍无法通过锁文件更新修复。** crates.io 当前列出的 `ironrdp-connector` 最新版是 `0.12.0`，其发布元数据精确要求 `picky = 7.0.0-rc.26`，并约束 `sspi` 为 `^0.23`。该 Picky 版本和 `sspi 0.23.0` 精确要求 `rsa = 0.10.0-rc.18`；`winscard 0.4.0` 也精确锁定同一 Picky/RSA prerelease 组合。RustSec 将 `rsa >= 0.10.0` 列为已修复版本。

上游已有较新的独立 crate 发布：`sspi 0.24.0`、`picky 7.0.0-rc.31`、`winscard 0.5.0` 和稳定版 `rsa 0.10.0`。这组新版将 RSA 要求改为 `^0.10`，但当前 `ironrdp-connector 0.12.0` 的直接精确 Picky pin 阻止该组进入现有依赖图；`sspi 0.23.1` 也仍精确要求 `rsa 0.10.0-rc.18`。因此仅升级 `sspi` 或锁文件不能消除 advisory。

恢复 RDP 候选安全评估的可执行条件是：上游发布兼容的 IronRDP connector 版本，允许使用已更新的 SSPI/Picky/WinSCard 与稳定 `rsa >= 0.10.0`；或者先做独立审阅的 connector 依赖 fork，再跑 RustSec、兼容平台构建/集成测试和真实 endpoint 安全验收。当前仍维持 RDP 产品 gate 关闭；该 prerelease 依赖链的漏洞、unmaintained/unsound 发现及剩余风险由独立审阅处理。该查询不证明 `rsa` 已进入 shipped desktop 二进制，也不替代 SBOM 或审计。
