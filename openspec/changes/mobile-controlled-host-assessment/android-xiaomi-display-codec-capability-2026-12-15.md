# Xiaomi 真机显示与编码配置只读盘点

观察时间：2026-12-14T20:59Z（上海时间 2026-12-15 04:59）。设备为 Xiaomi 2107119DC，Android API 34。本记录只包含设备显示模式和系统 codec 配置，不包含屏幕画面、账号或网络地址。

## 观察结果

- `wm size` 与 `dumpsys display` 均报告内屏为 `1080×2400`；当前活动模式为 `60.000004Hz`，系统列出的同分辨率可选模式还有 `90Hz`。它可用于真实设备 60/90Hz 移动 Agent 试验，但不是原生 4K 面板；屏幕模式枚举不等于 ScreenBridge 实际收帧率或显示帧率。
- `/vendor/etc/media_codecs.xml` 声明 `c2.qti.avc.encoder` 和 `c2.qti.hevc.encoder`，最大尺寸 `4096×2176`，并列出 `3840×2160@60` 与 `1920×1080@240` performance-point。这些是 ROM 对 codec 能力的静态声明。
- 同一 ROM 的 `/vendor/etc/media_codecs_performance.xml` 对 `c2.qti.hevc.encoder` 列出 `3840×2160` measured-frame-rate metadata `11–25fps`，`1920×1080` 为 `17–37fps`；AVC encoder 的 `1920×1080` metadata 为 `20–44fps`。这与静态 4K@60 performance-point 不一致，不能据此断言实际 4K@60 编码能力。
- 上述两个 performance XML 文件 SHA-256 相同，为 `03e85276a6b737fc43f85453f87d1cdaada0cd604b823acc4cc8f5d66e3031a2`；`media_codecs.xml` SHA-256 为 `ff581dc96b02fb4004356985b141023386b2191b2f892c36ffad6a812fde34d7`。`dumpsys media.codec` 在该设备返回 `Can't find service: media.codec`，本轮没有直接调用 `MediaCodecList` 创建编码器或运行 codec benchmark。
- 只读状态未找到 ScreenBridge Agent 的活动 MediaProjection 或 `MobileHostService`；`PROJECT_MEDIA` app-op 显示默认 `ignore`。本轮没有启动应用、请求/批准录屏、创建 VirtualDisplay、编码帧或连接 viewer。

## 验收边界

这是**真实设备能力配置盘点**，不是视频路径或性能实测。系统 codec XML 中的性能条目不是本轮生成的 benchmark 数据；实际 codec 选择、编码输出 FPS、画质、接收/显示帧、端到端延迟、CPU/PSS、电量、功耗和热状态仍未测。后续 Agent 媒体会话需在用户明确通过 Android 系统录屏确认后运行，并绑定实际 APK、host/viewer 与网络环境；未经该确认不得启动采集。

本设备不满足原生 4K 显示输入条件，但可作为 H.264/HEVC 移动被控端测试候选。静态配置中 4K performance-point 与 measured-frame-rate 的差异需通过实际编码/接收实验查明，不将其标作 4K@60 通过或 unsupported。

## 复查命令

~~~sh
# 先用 adb devices -l 找到该物理设备，并设 DEVICE_SERIAL；不要选 emulator。
adb -s "$DEVICE_SERIAL" shell getprop ro.product.model
adb -s "$DEVICE_SERIAL" shell getprop ro.build.version.sdk
adb -s "$DEVICE_SERIAL" shell wm size
adb -s "$DEVICE_SERIAL" shell dumpsys display
adb -s "$DEVICE_SERIAL" shell sed -n '230,282p' /vendor/etc/media_codecs.xml
adb -s "$DEVICE_SERIAL" shell sed -n '110,135p' /vendor/etc/media_codecs_performance.xml
~~~
