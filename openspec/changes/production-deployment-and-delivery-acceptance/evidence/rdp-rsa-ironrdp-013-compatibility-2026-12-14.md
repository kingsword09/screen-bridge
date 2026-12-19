# IronRDP 0.13.0 与 RSA advisory 兼容性复核（2026-12-14）

本记录只追踪 RDP candidate 的上游依赖兼容性，不是 RDP endpoint 验收、发布 SBOM 或独立安全审阅。机器可读哈希、命令和结论见同目录的 JSON。记录不含凭据。

## 观察

- crates.io 在 2026-12-14 发布 `ironrdp-connector 0.13.0`。其声明依赖 `ironrdp-pdu ^0.11`、`picky = 7.0.0-rc.31` 和 `sspi ^0.24`；对应新版 SSPI/Picky/WinSCard 均要求稳定 `rsa ^0.10`，满足 `RUSTSEC-2023-0071` 的修复范围。
- 对三个直接 IronRDP 依赖临时采用 0.13.0 组合后，release 测试编译在 connector 源码处失败：`ironrdp_pdu::rdp::rdstls` 与 `ironrdp_pdu::orders` 在解析到的 `ironrdp-pdu 0.11.0` 中不存在。该错误表示 connector 与其发布依赖的 PDU API 不匹配，不能把 crates.io 上的新版本当作可用修复。
- 失败后已恢复 `crates/rdp-connector/Cargo.toml` 到 `ironrdp-connector 0.12.0`，并恢复原锁图；当前图仍为 `picky rc.26 → rsa rc.18`、`sspi 0.23.0` 和 `winscard 0.4.0`。本记录绑定恢复后的 manifest/lock SHA，未把失败尝试留在工作树。

## 结论与门槛

RSA advisory 保持未 suppression，RDP 产品入口保持关闭。安全修复的下一步只能是等待与 PDU API 同步的 IronRDP connector release，或先取得独立审阅的 fork；之后必须重新执行 RustSec、Windows GNU/原生目标构建、依赖与源码清单、真实 RDP endpoint 的 CredSSP/NLA/TLS/首帧/input/断开验收。现有本机编译和 loopback 测试不能替代这些外部证据。

这是对上轮 `rdp-rsa-upstream-constraints-2026-12-14.md` 的补充，不修改当前 gate，也不宣称桌面发行版已包含该 RDP candidate。
