# 媒体设备矩阵与测量记录 v1.0

本文件定义本 change 的设备矩阵格式、结果状态和脱敏要求，并用一次本地 Mac self-test 验证模板字段。该示例是 loopback 自测记录，不能作为跨设备、Wi-Fi/公网、持续运行或高刷新率验收。

指标状态/单位以 [统一媒体测量方法 v1.0](measurement-methods-v1.md) 和 [JSON Schema](measurement-report-v1.schema.json) 为准；提交 JSON 记录可用 `python3 tools/media_report.py <report.json>` 校验。下方 YAML 是便于人工盘点的矩阵摘要，不替代逐指标的 `measured` / `unmeasured` 记录。

截至 2026-12-12 的历史 loopback、最新 skipped 报告、Android 实机参考与未覆盖桌面场景汇总见 [媒体路线图证据快照](evidence/media-roadmap-2026-12-12.md)。下方 Mac YAML 保留首次模板验证的历史局部结果；不代表最新运行状态，最新机器报告明确为 skipped。

## 填写规则

- 每份报告必须注明 schema 版本、UTC 时间、ScreenBridge 版本/commit、测试类型和重复编号。设备型号、OS 版本、显示器原生分辨率/刷新率、GPU/编码路径、网络类型/接口、请求值及实际协商值均需分别记录。
- 指标使用其实际来源和单位。观测不到的值写 `未测` 并说明原因；不得用估算值、配置请求值或其他设备结果补齐。
- 测试类型只能为 `real-device`、`local-loopback`、`emulator` 或 `ci`。只有 host 和 viewer 都是目标真机的 `real-device` 记录，才能用于对应设备组合的产品验收；本地 loopback、模拟器和 CI 记录只验证工具/协议/构建。
- 结果状态使用 `pass`、`fail`、`partial`、`unsupported`、`skipped`、`pending` 或 `blocked`。`pass` 要求该行声明的验收条件均有实测证据；`partial` 表示已获得部分数据但有指标未测；`fail` 表示至少一项验收失败。`unsupported` 必须有设备/系统/驱动能力证据；`skipped` 是本次有意未运行并注明原因；`pending` 尚未执行；`blocked` 有明确外部依赖。后三者都不计为通过。
- 报告不得包含密码、邀请代码、桌面截图/帧、证书私钥、完整主机名、MAC 地址、序列号、账号、私人 IP 或未脱敏日志。网络记为 `loopback`、`有线`、`Wi-Fi`、`公网` 等类型；确有排障必要时另存经授权且脱敏的材料。
- 每个测量值都应关联运行编号和采集方法。实际 FPS 应来自帧计数/时长观测，不可仅以请求 FPS 或刷新率代替；丢帧应有可解释的计数来源。

## 可复制模板

```yaml
schema: screenbridge.media-test-matrix
schema_version: "1.0"
run_id: "YYYYMMDD-platform-profile-repeat"
started_at_utc: "YYYY-MM-DDTHH:MM:SSZ or 未记录"
recorded_at_utc: "YYYY-MM-DDTHH:MM:SSZ"
screenbridge_version: ""
commit: ""
test_type: real-device | local-loopback | emulator | ci
result: pass | fail | partial | unsupported | skipped | pending | blocked
reason: ""
host:
  model: ""
  os_version: ""
  gpu_and_driver: ""
  encoder_and_codec: ""
viewer:
  model: ""
  os_version: ""
  gpu_and_driver: ""
  decoder_and_codec: ""
display:
  model: ""
  native_mode: ""
  requested_stream: ""
  negotiated_stream: ""
network:
  type: ""
  interface: ""
  path: ""
  conditions: ""
session:
  duration: ""
  power_and_thermal_state: ""
  content_class: ""
measurements:
  time_to_first_frame_ms: {value: "", source: ""}
  encode_time_ms: {value: "", source: ""}
  decode_time_ms: {value: "", source: ""}
  received_frames: {value: "", source: ""}
  displayed_frames: {value: "", source: ""}
  actual_fps: {value: "", source: ""}
  dropped_frames: {value: "", source: ""}
  end_to_end_p50_p95_ms: {value: "", source: ""}
  bitrate_mbps: {value: "", source: ""}
  cpu_gpu_memory_power_thermal: {value: "", source: ""}
artifacts:
  - ""
limitations:
  - ""
```

## 模板验证样例：Mac self-test

```yaml
schema: screenbridge.media-test-matrix
schema_version: "1.0"
run_id: "20261212-macos-4k60-loopback-01"
started_at_utc: "未记录"
recorded_at_utc: "2026-12-12T09:07:43Z"
screenbridge_version: "0.5.0"
commit: "829ea1a"
test_type: local-loopback
result: fail
reason: "self-test 中视频/HEVC 检查有数据，但文件安全连接因缺少当前会话密码而失败；该记录不计为设备验收通过。"
host:
  model: "Mac14,3 / Apple M2"
  os_version: "macOS 27.2.1 (26B131)"
  gpu_and_driver: "Apple GPU，10 核；系统集成图形驱动，单独驱动版本未测"
  encoder_and_codec: "VideoToolbox 硬件 HEVC；4:4:4 输出已观测"
viewer:
  model: "同一台 Mac14,3（本机 viewer）"
  os_version: "macOS 27.2.1 (26B131)"
  gpu_and_driver: "Apple GPU；系统集成图形驱动，单独驱动版本未测"
  decoder_and_codec: "VideoToolbox HEVC；4:4:4 解码 2 帧，失败 0 次"
display:
  model: "DELL U2520DR"
  native_mode: "3840x2160 @ 60 Hz"
  requested_stream: "3840x2160 @ 60 fps，HEVC，20 Mbit/s"
  negotiated_stream: "3840x2160 @ 60 fps，HEVC"
network:
  type: "loopback"
  interface: "lo0"
  path: "local-loopback"
  conditions: "同机本地连接；未测物理 LAN/Wi-Fi/公网吞吐"
session:
  duration: "2 秒流量观察窗口（self-test 另外包含连接与功能检查）"
  power_and_thermal_state: "未测"
  content_class: "普通桌面；报告注明静止桌面会减少变化帧"
measurements:
  time_to_first_frame_ms: {value: "33", source: "self-test 输出；关键帧"}
  encode_time_ms: {value: "12.4", source: "self-test 延迟统计；ms，采样窗口内汇总"}
  decode_time_ms: {value: "未测", source: "未单独输出解码耗时分布"}
  received_frames: {value: "134 累计；2 秒窗口 95 帧更新", source: "self-test 统计；静止桌面下不代表编码器最大 FPS"}
  displayed_frames: {value: "未测", source: "self-test 未单独计数实际屏幕呈现帧"}
  actual_fps: {value: "未测", source: "未证明是连续编码/显示帧；不以 95/2 秒推断目标 FPS"}
  dropped_frames: {value: "未测", source: "self-test 输出未提供丢帧计数"}
  end_to_end_p50_p95_ms: {value: "整场逐帧 p50/p95 未测；区间均值中位数 12.9 / 区间 p95 中位数 14.6", source: "采集到交给解码；4 个 500 ms 区间。区间汇总不是整场逐帧 p50/p95"}
  bitrate_mbps: {value: "2.3", source: "self-test 2 秒画面流量观测；目标码率为 20 Mbit/s"}
  cpu_gpu_memory_power_thermal: {value: "未测", source: "本次 self-test 未记录这些资源指标"}
artifacts:
  - "tools/selftest-mac.sh 2 的终端报告；本文件只保存脱敏结果，不包含原始日志、主机名或画面"
limitations:
  - "loopback 自测不是两台真实设备间测试，也不计入 4K@60 跨设备验收"
  - "self-test 另有文件连接检查失败：缺少当前会话密码；HEVC/延迟数据只说明本机观测路径可运行"
  - "未测试 1440p@120/144、1080p@144、30 分钟持续运行、Wi-Fi、公网、CPU/GPU 占用、功耗或热状态"
```

2026-12-13 重新读取 macOS `system_profiler SPDisplaysDataType -json`：当前外接 DELL U2520DR 报告的面板像素分辨率为 3840×2160（2160p），当前活动缩放模式为 1920×1080@60.00Hz。序列号未保存。该盘点确认连接着 4K/60 显示器，但没有运行 ScreenBridge 采集、跨设备 viewer 或真实 4K stream，因此不能作为 2.1 通过证据；当前活动刷新率也不证明显示器的完整可选模式集合，不据此把 120/144Hz 场景归为 unsupported。

当前桌面媒体基准可确认的硬件仍为上述 macOS host/viewer 和一台面板像素分辨率 4K、活动缩放模式 60Hz 的显示器。另有 BKL-AL20→Mac 的真实 Android 800×1600 LAN 视频观测，归属于移动被控 change，不替代桌面 4K/高刷矩阵。Windows host/viewer 与高刷新率显示器尚无可用验收记录；不得将仓库中既有目标平台支持声明当作本次硬件盘点结果。

2026-12-14 复核见[当前媒体路线图](evidence/media-roadmap-2026-12-14.md)：本地 `dist/ScreenBridge.app` 在无现有 Screen Recording 授权时安全跳过，新的指标均保持 `unmeasured`。该 app bundle ad-hoc 签名，不能因文件存在推断其获得用户授权。
