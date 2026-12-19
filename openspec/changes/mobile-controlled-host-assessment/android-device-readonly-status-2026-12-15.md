# Android 设备只读状态复核 — 2026-12-15

复核时间：2026-12-14T19:12:02Z（上海时间 2026-12-15 03:12）。工作树 HEAD 为 `abc37f2` 且含未提交改动。设备 serial 未写入报告。

| 设备 | 只读结果 |
|---|---|
| HUAWEI BKL-AL20 / Android 10 API 29 | Agent `0.1.0-agent` / versionCode `100` 已安装；设备 APK SHA-256 `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`，与当前本地 Debug Agent SHA `4e20f2a21da694d692200227260c96639617805b351b8051c5789c42a189aec9` 不同。Agent service 与 ScreenBridge MediaProjection 均未运行。 |
| Xiaomi 2107119DC / API 34 | 未安装 ScreenBridge controller 或 Agent；无活动 Agent service/MediaProjection。 |
| Android 模拟器 | 3 个 ADB target（API 35 两个、API 36 一个）；其中一个 API 35 emulator 安装了 Agent，但没有运行 service/MediaProjection。本机记录中不将它们算作真机证据。 |

本次仅执行 ADB 设备/包状态读取、已安装 Agent 版本与 `base.apk` 哈希读取，以及按 ScreenBridge package 过滤的 service/MediaProjection 状态读取。没有安装/更新、启动/停止、点按 UI、授予/撤销权限、采集画面或连接 viewer/endpoint。Android 权限说明要求用户在 Agent 中明确点击授权并在系统 MediaProjection 对话框确认；当前没有启动录屏。

该状态只说明设备现有安装和服务闲置情况。HUAWEI 当前安装包不是本机最新 Debug 候选；本次没有生成新的媒体、升级或性能数据。历史 LAN 观测仍绑定其原始 APK 哈希，不能转移到当前或未来包。机器可读字段见同名 JSON。
