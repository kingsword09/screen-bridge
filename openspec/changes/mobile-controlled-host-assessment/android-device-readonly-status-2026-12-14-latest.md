# Android 设备只读状态复核 — 2026-12-14

复核时间：2026-12-14（本机 ADB 只读命令）。本次没有安装、覆盖、启动、停止应用，没有请求 MediaProjection，也没有触碰当前前台 Agent 会话。

| 设备 | 只读结果 |
|---|---|
| HUAWEI BKL-AL20 / Android 10 API 29 / serial `P7C0217B28007565` | Agent 包存在，versionName `0.1.0-agent`、versionCode `100`；安装 APK SHA-256 `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`；`dumpsys media_projection` 为 `null`；前台 resumed activity 为 Agent `MainActivity`；`/data` 可用约 6.2 GB。 |
| Xiaomi 2107119DC / serial `6491b377` | 未发现 ScreenBridge Agent 包；Launcher 为 resumed activity；只读取包列表和存储，不改变设备。 |

本次结果只绑定设备当前安装身份和投屏状态。它不代表新 APK 的安装升级、媒体收流、物理呈现、功耗或权限实验；当前前台 Agent 会话因未获准打断而保留。历史 LAN 观测仍只适用于其原始 APK SHA，不能转绑到其他候选包。

## 2026-12-14T12:15Z 只读复核

再次仅对已登记的 HUAWEI BKL-AL20 执行只读 ADB 查询：model/API 仍为 BKL-AL20/29，Agent package 为 `0.1.0-agent` / versionCode `100`，设备上 `base.apk` SHA-256 仍为 `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`；MediaProjection 仍为 `null`，Agent `MainActivity` 仍在 resumed 状态。该值与本机 2026-12-14 当前 Debug Agent APK `4e20f2a21da694d692200227260c96639617805b351b8051c5789c42a189aec9` 不同，故新本机构建尚未在该设备得到安装身份/刷新验收。本轮未安装、覆盖、启动、停止、点按或请求授权，保留前台会话。未重新读取 Xiaomi 或任何 emulator；历史 LAN 测量不转移到任一新 APK。

## 2026-12-14T13:50Z 只读准入状态跟进

只读 ADB 枚举发现当前共有 6 个已连接设备条目；对 HUAWEI BKL-AL20/API29 查询后确认 Agent 包仍存在、Agent Activity 处于 resumed 状态，MediaProjection 服务没有活动投影。本轮未读取设备 serial、已安装版本或 APK hash，也未安装/覆盖/启动/停止应用、点按屏幕、请求授权或采集画面。结构化摘要见[本次只读跟进 JSON](android-device-readonly-current-followup-2026-12-14.json)。前台会话保持原状；该结果不构成 Android 采集、v3 收流或实机连接验收，也未将模拟器条目计为真机证据。
