# RustSec 当前数据库复扫 — 2026-12-14T13:06Z

为避免沿用 2026-12-11 的 advisory snapshot，本轮先将隔离目录 `/tmp/screenbridge-advisory-db` fast-forward 到 RustSec `main` commit `2aa72f01d9f4cb3f1a61fc63604a78a6c08caee1`（数据库时间 `2026-12-14T12:51:05+01:00`），再使用 cargo-audit 0.23.0 扫描当前 `Cargo.lock`。

## 当前结果

| 项目 | 结果 |
|---|---|
| lockfile SHA-256 | `1ddfd374d699c44a03d3d22ac12fd5578807957a9f83284f0fd732b58aabc683` |
| cargo-audit SHA-256 | `2711b4310e084d384997abac91ce9d7bf3151740d49825c84edcdd3ee280ff8b` |
| advisory DB commit | `2aa72f01d9f4cb3f1a61fc63604a78a6c08caee1`，1643 advisories |
| 扫描依赖数 | 1093 |
| vulnerabilities | 1：`RUSTSEC-2023-0071`，`rsa 0.10.0-rc.18` |
| unmaintained warnings | 10 |
| unsound warnings | 9 |
| yanked warnings | 0 |
| 原始 JSON SHA-256 | `ffcbfbd4f9a943a89c98323792f6fea91f530f07bc3e4a066f224d2dbc9cc0c7` |

cargo-audit 返回 exit 1 是因为上面唯一 vulnerability 仍存在；本轮没有 suppression。与12-11数据库快照比较没有新增 lockfile findings，RSA仍被 IronRDP/SSPI/Picky prerelease pin 阻断；剩余19项 unmaintained/unsound 的依赖路径归组见 [路径复核](rustsec-maintenance-soundness-paths-2026-12-14.md)。详细 machine output 保存在[当前数据库 JSON](rustsec-lockfile-audit-2026-12-14-current-db.json)。

复扫仅更新了 `/tmp` 下 advisory 数据库并读取仓库锁文件；未修改 `Cargo.toml`、`Cargo.lock`、依赖 suppression 或产品 gate。本结果仍是 lockfile scan，不是最终 binary SBOM、运行时 reachability、严重度 disposition 或独立安全审阅。
