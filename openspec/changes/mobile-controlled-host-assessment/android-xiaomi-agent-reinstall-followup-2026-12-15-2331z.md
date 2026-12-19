# Xiaomi Agent 当前候选覆盖安装复验

观察时间：2026-12-14T23:31Z（上海时间 2026-12-15 07:31）。设备 Xiaomi 2107119DC/API34，ADB serial `6491b377`。

- 对当前 `mobile/android/app/build/outputs/apk/agent/debug/app-agent-debug.apk` 执行 `adb install -r`，返回 `Success`；没有卸载、清除数据或修改系统权限。
- 本地候选与安装后 `pm path` 的 `base.apk` SHA-256 均为 `10b473eb9e143a42fee304438584c940938a5f7e515b63c6d667be93eb27a7c0`，字节比较通过。
- 包元数据：versionName `0.1.0-agent`、versionCode `100`、firstInstallTime `2026-12-15 04:04:09`、lastUpdateTime `2026-12-15 07:31:34`。这仍是同 Debug 包覆盖安装，不是上一受支持 Release 升级。
- `dumpsys activity services` 没有 ScreenBridge `MobileHostService`；`dumpsys media_projection` 当前显示的是系统包 `com.xiaomi.mirror` 的 `TYPE_SCREEN_CAPTURE`，不是 ScreenBridge Agent。该系统投影不是本次操作创建的；本轮没有请求或批准 Agent 的录屏对话框、没有启动 Agent Activity、没有创建 VirtualDisplay 或连接 viewer。

这次复验只证明当前 Debug APK 的真实设备覆盖安装和字节一致性；它不证明 MediaProjection、收流、显示、输入、延迟、功耗、升级迁移或 release 签名。
