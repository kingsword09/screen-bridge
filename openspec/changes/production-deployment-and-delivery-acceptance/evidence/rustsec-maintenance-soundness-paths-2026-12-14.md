# RustSec 维护状态与 soundness 依赖路径复核 — 2026-12-14

本记录按当前 Cargo.lock 逐个复查 RustSec 扫描中的 10 条 unmaintained 和 9 条 unsound 发现。原 advisory ID 与版本来自 [RustSec audit JSON](rustsec-lockfile-audit-2026-12-14.json)；使用 Cargo 1.100.1、`cargo tree --locked --offline --target all -i PACKAGE@VERSION -e normal,build` 取得所有目标平台的反向 normal/build dependency path。每个命令对应的完整脱敏树和 SHA-256、Cargo.lock SHA 及扫描数据库 commit 已保存到[机器可读记录](rustsec-maintenance-soundness-paths-2026-12-14.json)。

## 依赖图归组

| 范围组 | Package/version | Advisory |
|---|---|---|
| ScreenBridge UI/client 依赖图 | `chrono 0.4.45` | RUSTSEC-2026-0543 (unmaintained) |
| ScreenBridge UI/client 依赖图 | `instant 0.1.13` | RUSTSEC-2024-0384 (unmaintained) |
| ScreenBridge UI/client 构建宏图 | `paste 1.0.15` | RUSTSEC-2024-0436 (unmaintained) |
| ScreenBridge UI/client 依赖图 | `rustls-pemfile 2.2.0` | RUSTSEC-2025-0134 (unmaintained) |
| ScreenBridge UI/client 依赖图 | `ttf-parser 0.25.1` | RUSTSEC-2026-0192 (unmaintained) |
| ScreenBridge Linux UI 目标依赖图 | `zbus_names 4.3.5` | RUSTSEC-2026-0371 (unmaintained) |
| ScreenBridge Linux UI 目标依赖图 | `zvariant 5.15.1` | RUSTSEC-2026-0370 (unmaintained) |
| ScreenBridge Linux UI 目标依赖图 | `zvariant_derive 5.15.1` | RUSTSEC-2026-0372 (unmaintained) |
| 独立 RDP candidate 依赖图 | `pin-utils 0.1.1` | RUSTSEC-2026-0441 (unmaintained) |
| 独立 RDP candidate 依赖图 | `atomic-polyfill 1.0.3` | RUSTSEC-2023-0089 (unmaintained) |
| 独立 RDP candidate 依赖图 | `heapless 0.7.17` | RUSTSEC-2026-0574, -0575, -0576, -0577, -0578, -0579, -0580, -0581, -0582 (9 unsound findings) |

## 解释与限制

- `atomic-polyfill` / `heapless` 来自 `winscard 0.4.0 → iso7816 0.1.4 → heapless 0.7.17`，继续通过 `sspi 0.23.0 → ironrdp-connector 0.12.0` 到独立 `screenbridge-rdp-connector` workspace crate。结合 RDP crate 的锁定依赖路径，这 3 个 package/version 当前归入 RDP candidate；RDP 产品门关闭，仍不能据此 suppression 或接受相关发现。
- `chrono`、`instant`、`paste`、`rustls-pemfile`、`ttf-parser` 与 Zbus/Zvariant 家族的反向依赖至少有一条抵达 `screenbridge-ui` / desktop client。`zbus_names`、`zvariant` 和 derive 路径经过 Linux accessibility/desktop portal 包；记录针对 all-target graph，不能推成每个平台或最终二进制都包含这些代码。
- RustSec findings 是 advisory 状态，不等同漏洞严重度或可利用性裁决。此处没有查验每条 advisory 的运行时可达性、实际 feature 使用、二进制组成、上游替代 API 或接受风险；未更新依赖、未忽略 advisory、未填写 disposition。独立审阅者须在冻结候选上完成 target/feature/产物映射及修复或接受决定。
- 该整理没有覆盖 Cargo dev-only edge，因为反向树显式请求 normal/build；它也不覆盖 Gradle、Swift/Apple SDK、Windows SDK、容器或发布 runner 依赖。本记录不是 SBOM 或独立审计。
