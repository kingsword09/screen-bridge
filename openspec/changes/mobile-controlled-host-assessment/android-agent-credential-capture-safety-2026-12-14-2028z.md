# Android Agent 屏幕采集前凭据遮蔽与 Xiaomi 安装复核

观察时间：2026-12-14T20:28Z（上海时间 2026-12-15 04:28）。候选源码 HEAD `abc37f2`，工作树 dirty。

## 实现与回归

- Agent 控制密码现在默认遮罩；仅在 stopped 状态可显式显示或复制，Agent 进入 Starting/Streaming 后移除这两个操作。
- 用户点击“启动 Agent 并授权屏幕录制”时，先隐藏明文密码，等待 Compose 提交遮罩帧；再检查剪贴板是否同时匹配本 Agent 的固定标签和当前密码，只有精确匹配时才清除，然后才发起系统 MediaProjection intent。其他应用或过期剪贴板内容不清除。
- 新增两个 Android 单元测试：默认遮罩/显式显示语义，以及当前剪贴板精确匹配、陈旧密码/其他应用标签/空值拒绝。
- `tools/build-android.sh` 成功，Controller 与 Agent Debug 单测各57项通过，0 failure/error/skipped；双ABI FFI、Debug APK、16KiB native/ZIP 对齐、85个 Gradle runtime 组件与170个产物、双ABI各278项Rust source inventory及4个native binding均通过。APK仅为本地Debug签名。

## Xiaomi 2107119DC / Android 14 API34

- Agent Debug 更新使用标准 `adb install -r` 成功；安装后 `base.apk` SHA-256 `10b473eb9e143a42fee304438584c940938a5f7e515b63c6d667be93eb27a7c0` 与上述候选一致，versionName `0.1.0-agent`、versionCode `100`。
- 更新后 launcher `MainActivity` 启动成功。只读检查显示 MediaProjection inactive、MobileHostService inactive。Android POST_NOTIFICATION app-op 为 `ignore`；本次没有点击系统通知提示，也没有触发 MediaProjection 权限对话框。
- 设备在更新前安装的旧 Agent 已是本项目刚安装的 Debug 版本；这个同版本 Debug 覆盖更新不构成从上一受支持发行版升级。未连接 viewer/endpoint，未采集或发送屏幕帧，未测延迟/资源/功耗。
- 本次不读取屏幕截图、应用视图树或账号信息。屏幕采集仍须用户在 Agent 中显式点击，并在系统 MediaProjection 对话框亲自确认；开始前应切换至不含私人内容的测试画面。
