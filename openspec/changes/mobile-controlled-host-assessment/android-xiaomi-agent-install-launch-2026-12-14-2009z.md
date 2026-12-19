# Xiaomi Android Agent 本机安装与启动检查

观察时间：2026-12-14T20:09Z（上海时间 2026-12-15 04:09）。

- 设备：Xiaomi 2107119DC，Android API 34，ADB 识别为物理设备，不是 emulator。
- 安装候选：Agent Debug，versionName `0.1.0-agent` / versionCode `100`，SHA-256 `49edd70a9622e3105f9e3526448c9f5c0a9b04842ef7f3cd928a80944bc8ec8c`；安装后只读 `base.apk` 哈希与候选完全匹配。
- 首次 `adb install` 返回 `INSTALL_FAILED_USER_RESTRICTED: Install canceled by user`；按用户随后“再装一次”的指示，仅通过 Android 标准安装流程重试，第二次安装成功。没有通过修改系统设置或其他方式绕过确认。
- 使用 launcher activity 启动 Agent 主界面成功；只读 `dumpsys` 显示 MediaProjection 无 ScreenBridge Agent 投影、`MobileHostService` 未运行。`POST_NOTIFICATION` app-op 为 `ignore`；应用 `MainActivity` 会在 Android 13+ 启动时申请通知权限，本次没有点击/批准该权限提示。
- 当前包是新安装，设备之前没有安装 Agent，因此不构成从上一受支持发行版升级，也没有验证迁移/配置保留。
- 本次没有按“启动 Agent 并授权屏幕录制”，没有确认 MediaProjection 系统对话框、启动采集服务、连接 viewer/endpoint、采集或传输屏幕内容。

结果：**真实设备安装与主界面启动通过；屏幕共享、实际视频收流、输入、资源/延迟/功耗和升级验收未执行。** 新设备结果只绑定上述 Debug APK SHA，不代表正式签名发行包。

## 2026-12-14T20:39Z 覆盖安装复核

- 按用户再次安装的指示，对同一台 Xiaomi 2107119DC（序列号 `6491b377`，Android API 34）执行 `adb install -r`，ADB 返回 `Success`。使用 `-r` 覆盖安装，没有先卸载应用。
- 安装候选为 `mobile/android/app/build/outputs/apk/agent/debug/app-agent-debug.apk`，versionName `0.1.0-agent` / versionCode `100`，SHA-256 `10b473eb9e143a42fee304438584c940938a5f7e515b63c6d667be93eb27a7c0`。
- 重新读取安装后的 `pm path` 并拉取 `base.apk` 后，设备文件与候选 SHA-256 相同，`cmp` 字节比较通过。设备 `firstInstallTime` 保持 `2026-12-15 04:04:09`，`lastUpdateTime` 更新为 `2026-12-15 04:39:57`。
- 本次仅验收覆盖安装及 APK 一致性；没有启动应用、确认 Android 系统录屏提示、启动 MediaProjection 或连接 viewer/endpoint。安装数据是否保留没有通过应用界面逐项检查。
