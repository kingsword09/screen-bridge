# 真实 coturn relay-only 与 PAKE 内部集成记录

此记录按任务日期 2026-12-13 归档。执行环境工具时钟在采集证据时为 2026-12-12T23:02:49Z；没有修改系统时钟。结构化结果见 [JSON](real-local-coturn-relay-pake-2026-12-13.json)，其 result 字段转录自最终 runner 的真实返回。

## 实测范围

实际运行 coturn 4.6.3、Rust signaling release ELF 和两个 production `join_host`/`join_viewer` peer。它们处于唯一命名的 Docker internal 网络，没有宿主 published ports。signaling 在 probe 容器中仅绑定 loopback，peer 使用允许本地开发的 `ws://127.0.0.1:8787`；本次没有通过 Caddy/WSS。真实 invite API 和配对响应负责向 peer 下发真实 signaling 签发的限时 TURN 凭据。

这证明内部 Docker 网络内，真实 coturn 可以承载强制 relay-only 的 ScreenBridge PAKE 与合成会话载荷。公开 DNS、外部 WSS 信任、跨网络 NAT/防火墙、真实设备画面、UI 路径标签、媒体编解码、时延/丢包和性能均未验证。不能将本次结果替代 production task 2.1–2.3 的公网验收。

## 路径和安全结果

| 检查 | 真实结果 |
|---|---|
| nominated candidate pair | host/viewer 均从实际 ICE transport 读取 selected pair，local 与 remote 类型全部为 Relay |
| 实际 SDP 候选 | 两端 local/remote 共四份 description 均为 relay=2，host/srflx/prflx/unknown=0；报告仅含计数 |
| PAKE | production controller/host 在已连接的 DataChannel 内使用相同临时密码完成双向确认 |
| control | 双向经过现有 v3 AEAD；反向 40 KiB 控制记录完成 16 KiB 分片及重组，并逐字节验证 |
| media | 双向发送合成 `U_VIDEO` 与 `U_NACK` 数据，经现有认证媒体记录验证；不包含真实视频 |
| 错误密码 | 使用新 invite 与新 relay-only ICE 会话；controller error chain 必须包含 typed `Spake2Error::ConfirmationFailed`，且 host 也失败；任意双端 I/O 错误不能记为密码拒绝 |
| 清理 | 删除本轮随机 label 的全部容器与 network 后，再按 label 核验均无残留；临时配置目录与 Docker config 删除 |

最终 runner 返回 `ready=true`、`cleanup=completed`。它只代表本表中的内部集成范围，不代表整体项目或生产部署就绪。

## mDNS 初始化缺陷与修复

首次真实集成在创建 peer 时失败。有限错误分类与无 TURN 初始化探针把失败定位到 `PeerConnectionBuilder::build`。同一内部网络、同一 ELF、非 root/read-only/no-new-privileges 约束下进行四组顺序对照：

| capability 配置 | mDNS | build、两 DataChannel、offer、gather、close |
|---|---|---|
| cap-drop ALL | 默认 QueryOnly | build_peer 失败，固定码 webrtc_other_error |
| cap-drop ALL | Disabled | 全部通过 |
| image 默认 | 默认 QueryOnly | build_peer 失败，固定码 webrtc_other_error |
| image 默认 | Disabled | 全部通过 |

webrtc 0.21.3 的 driver 在 mDNS 未禁用时会先创建 multicast socket，即使 ICE policy 已是 relay-only；本机 Kiri 环境该默认初始化路径不可用。实验没有判定具体内核 errno，也没有将错误归因于 cap-drop。修复只在 production `relay_only=true` 时显式选择 mDNS Disabled：纯 relay 无需查询对端 `.local` host candidate。direct 配置仍使用原 `SettingEngine::default()`；probe 继续保留 cap-drop ALL，生产 Compose 未改变。修复后同一个真实 coturn runner 首轮即通过。

## 版本与复跑

最终 signaling ELF SHA-256 为 `46f043c29746e484fe9f72905bfe6788086d1051407c9f0d0c4c65944f49e5ec`；probe ELF 为 `1082e3d0f929c80389d6ce4e65add35468df32ec10673723c8f39d476c45afb0`；runner 为 `81cb73c63626fb50aa01cb4cb31079d6c0f250d3392ef88cac31a616c2f2c742`。各源码与 Cargo.lock 的 SHA-256 见 JSON。源码为尚未提交的当前工作树，不声称绑定发行 tag。

Linux probe 由 `rust:1.91-bookworm` 执行 `cargo build --locked --release -p screenbridge-internet-transport --example coturn_relay_probe` 产生，沿用 `target/connectivity-smoke` 独立 Linux target cache。本地已有镜像为 `coturn/coturn:4.6.3` 与 `debian:bookworm-slim`，runner 不执行 pull 或 registry 登录。准备这两个 Linux ELF 后在仓库根目录运行：

```sh
python3 deploy/connectivity/coturn_relay_probe.py
```

runner 仅使用本地 Unix-socket Docker context。秘密随机生成于 0700 临时目录中的 0600 配置文件，probe PAKE 密码通过 stdin 文件输入，配置只读挂载；不进入命令参数、创建时容器环境、日志或报告。coturn 在本机 Kiri 保留 image 默认 capability，仍为非 root/read-only/no-new-privileges；probe cap-drop ALL。两服务使用 log-driver none，signaling 输出重定向至 `/dev/null`；原始错误、SDP、候选地址、invite、凭据和媒体内容不进入报告。

## 验证

Linux locked release build、2 项 library evidence 测试与 2 项 example 测试通过，分别保护 actual SDP 类型计数、relay-only mDNS 配置、有限错误映射和严格错误密码归因。9 项 Python runner 测试通过，覆盖输出字段白名单、direct candidate 拒绝、候选计数边界、安全失败分类和异常后的清理。单测只保护实现边界，真实服务通过结论来自最终 coturn 演练。
