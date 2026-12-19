# RustSec 锁文件安全扫描 — 2026-12-14

## 结果

用隔离安装的 cargo-audit 0.23.0 扫描当前 dirty 工作树的 `Cargo.lock`。Cargo.lock SHA-256 为 `1ddfd374d699c44a03d3d22ac12fd5578807957a9f83284f0fd732b58aabc683`；扫描了 1,093 个锁定依赖，对照 RustSec advisory 数据库 1,641 条记录，数据库 commit `9af89d8dc6de67777f9d58b78106c8add835ea2b`（2026-12-11 09:57:40 +01:00）。完整脱敏汇总见 [机器可读报告](rustsec-lockfile-audit-2026-12-14.json)。

本机 cargo-deny 0.18.2 使用现成缓存运行时，因一条 RustSec advisory 使用 CVSS 4.0 而无法解析数据库；未将此失败当作干净扫描。随后在 `/tmp/screenbridge-cargo-audit` 隔离安装 cargo-audit 0.23.0、更新独立的 `/tmp` RustSec 数据库并完成以上扫描。项目 Cargo.toml/Cargo.lock 没有被工具安装或审计命令自动改写；仅下述明确记录的四个锁文件版本被手工检查后更新。

初次扫描发现 4 条漏洞 advisory，其中三条针对 `serde_json 1.0.154`。在锁文件中将它更新到已修复的 `1.0.157` 后，这三条不再出现。扫描还报告 `serde`、`serde_core`、`serde_derive` 1.0.229 为 yanked；三者现已更新到 1.0.230，最终报告不再列出 yanked crate。

最终锁文件仍有一条漏洞：`RUSTSEC-2023-0071`（Marvin RSA timing attack），`rsa 0.10.0-rc.18`。依赖树将它定位在独立的 `screenbridge-rdp-connector` 候选 crate，经 `ironrdp-connector 0.12.0`、`sspi 0.23.0`、`picky 7.0.0-rc.26` 与 `winscard 0.4.0` 引入。当前 `screenbridge` 桌面产品的正常依赖图不包含此 RDP crate，且 RDP 产品入口仍关闭；该发现因此是启用候选 RDP connector 前的安全阻断，而不是对当前 shipped client 可达漏洞的声明。

不能只升级锁文件解除该风险：`picky 7.0.0-rc.26` 明确要求 `rsa = "=0.10.0-rc.18"`，`sspi 0.23.0` 也精确绑定该 Picky prerelease；`cargo update -p rsa --precise 0.10.0` 因精确依赖冲突被 Cargo 拒绝。crate index 当前未提供 IronRDP 0.13.0；须待兼容的 IronRDP/SSPI/Picky 发布或由维护者审阅并更新该 connector 依赖栈后，重新跑安全策略和真实 endpoint 验收。未对该 advisory 做 ignore 或 waiving。

2026-12-14T12:12Z 只读复核 crates.io 上游约束：IronRDP connector 仍以 `picky = 7.0.0-rc.26` 精确 pin 且 `sspi ^0.23`；`sspi 0.23.1` 仍精确 pin `rsa 0.10.0-rc.18`。虽然 `sspi 0.24.0`、Picky `7.0.0-rc.31`、WinSCard `0.5.0` 与稳定 `rsa 0.10.0` 已发布并采用兼容的 `^0.10` RSA 约束，当前 connector 的精确 Picky pin 仍阻止其安全升级组合。带 crates.io API 响应 SHA 的详情见[上游约束复核](rdp-rsa-upstream-constraints-2026-12-14.md)及[JSON](rdp-rsa-upstream-constraints-2026-12-14.json)；不更改或抑制 advisory，RDP 产品 gate 继续关闭。

最终扫描另报 10 个 unmaintained 与 9 个 unsound advisory；清单及 package 版本均列在 JSON 报告中，没有用 suppression 隐藏。`heapless 0.7.17` 的 unsound 条目来自同一 RDP/WinSCard 依赖分支。它们仍需按实际使用路径、平台和功能评估，并由独立审阅者决定修复或处置；本扫描本身不是法律许可审查、二进制 SBOM 或独立安全审计。

2026-12-14T12:19Z 完成所有剩余 19 条维护/soundness finding 的 Cargo 反向依赖路径归组：`atomic-polyfill`、`heapless`、`pin-utils` 3 个 package/version 属于独立 RDP candidate 路径，其余8个 package/version 至少有一条 all-target normal/build 图路径到达 ScreenBridge UI/client（其中 Zbus/Zvariant 系列经过 Linux UI 依赖）。完整去重映射、逐包命令和树哈希见[路径复核报告](rustsec-maintenance-soundness-paths-2026-12-14.md)及[JSON](rustsec-maintenance-soundness-paths-2026-12-14.json)。没有根据图路径 suppression 或接受任何 finding；这不是最终二进制归属、运行时可达性或严重度结论，仍由独立审阅者处置。

此前 workspace 回归在并行 harness 中偶发 direct-ICE timeout；检查确认同一 crate 的五个本地 ICE 集成测试会竞争 UDP/mDNS 运行时。新增 `ICE_INTEGRATION_TEST_LOCK` 仅在 `#[cfg(test)]` 下串行这些测试，不改变生产 transport。修复后默认并行的 `screenbridge-internet-transport` 9/9 通过，最终 `cargo +1.100.1 test --workspace --release --locked --offline` 通过 **251 项、0 失败、1 项既有 ignored**，完整 signaling/DataChannel 集成测试通过。日志 SHA-256 `8a02bbd0cebbb95e517a02c1121abec6df23a7dd69d8e0d372ee7efcc937be20`。最终锁文件下的 wildcard direct-path 诊断也通过；这些仍是同机/loopback 证据，不是公网/NAT/真实媒体验收。

## 边界

本扫描针对 Cargo 锁文件，不证明锁定的每个包都进入各发行产物，也不覆盖 Gradle、Swift/Apple SDK、Windows SDK、容器层、构建 runner 或镜像来源。该证据仅补充独立审阅包；production task 5.2 仍须由非本实现作者完成并记录范围、发现、严重度和 disposition。
