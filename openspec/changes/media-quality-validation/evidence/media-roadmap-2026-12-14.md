# 2026-12-14 媒体设备与 self-test 复核

本记录绑定本地 dirty 工作树 HEAD `abc37f2`，只更新设备与权限预检事实，不代表发布候选或媒体验收通过。

## Mac 设备与权限状态

| 项目 | 当前观察 | 验收含义 |
|---|---|---|
| 主机 | Mac14,3 / Apple M2，macOS 27.2.1 (26B131) | 可用于本机编码、解码与 self-test；没有第二台桌面 viewer 证据。 |
| 显示器 | DELL U2520DR，面板像素3840×2160；活动 UI 缩放模式1920×1080@60.00Hz | 证明连接了4K面板并运行于60Hz活动模式；不证明 ScreenBridge 流以4K协商，也不证明144Hz能力上限。 |
| `/Applications/ScreenBridge.app` | 缺失 | 用户此前授权的固定 bundle 路径目前不可用。 |
| `dist/ScreenBridge.app` | 存在；bundle id `io.github.kingsword09.screenbridge`，版本0.5.0/build `202612121741`，ad-hoc签名 | 文件存在不代表该 bundle 身份获得 Screen Recording 授权。 |
| 2026-12-14 self-test | `tools/media_benchmark.py --selftest --app dist/ScreenBridge.app --seconds 2` 返回2；`CGPreflightScreenCaptureAccess()` 拒绝，报告状态为 `skipped` | 没有启动媒体 host、捕获屏幕或请求系统权限；所有流与性能指标保持 `unmeasured`。报告为[脱敏 JSON](../samples/mac-selftest-2026-12-14-dist-bundle.json)。 |

运行前后分别记录了已有 `selftest.log` 与 `selftest-telemetry.jsonl` 的 SHA-256；测试后两文件均按原字节恢复。新报告经 `python3 tools/media_report.py` 校验，未保存原始 stdout、画面、peer 地址或 telemetry。

## 媒体验收边界

- 4K面板和 VideoToolbox 离屏结果都不能替代 ScreenBridge host/viewer 的真实媒体会话。桌面4K@60 H.264/HEVC、1440p@120/144、1080p@144、30分钟热稳定、公网媒体仍未测。
- Android历史180.802秒 LAN 样本仍绑定 Agent SHA-256 `3aa7cd1cefdada561f03b8aeccec2aa4d856cfc2e14b124c1d3e065ca02662d4`；当前安装/本地候选为 `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`，没有将旧结果转移到新包。新设备采集仍需用户完成 MediaProjection 授权。
- 本地 codec 离屏比较不覆盖 ScreenBridge 端到端画质、延迟、资源与功耗；AV1兼容真机同内容对照仍未执行，运行时不启用AV1。

## 当前任务状态

OpenSpec `media-quality-validation` 仍为6/11项完成。任务2.1、2.2、2.3、2.4和3.2保持未完成；本次硬件/权限快照只为之后的获准运行提供当前环境证据，没有把 skipped、离屏或历史设备记录升级为 pass。

## 2026-12-14T12:48Z 测量工具正确性跟进

对 benchmark/report 转换路径复核发现旧报告在缺少 codec 请求行时将实际协商的 H.264/HEVC 回填为 `stream.requested.codec`，且把不完整的 `session_start` 宽高/FPS/codec 字段包装成完整 negotiated 记录。HEVC 4:4:4 遥测已显式给出 `HEVC_444`，转换器又追加后缀会错误变成 `HEVC_444_444`。现修正为：self-test 明确输出每次请求 `H.264`、`HEVC` 或 `自动`；缺少请求证据的旧日志写 `unmeasured`；只有完整且有效的协商宽高、fps、codec 才记录 measured；4:4:4 codec 不重复改写。报告 validator 也拒绝 NaN/Infinity，避免非标准 JSON 与伪数值流入测量表。

验证结果：`test_media_benchmark.py` 12项、`test_media_report.py` 9项通过；全 `tools` 167项、connectivity 53项通过，`xcrun swiftc -parse host/Sources/ScreenBridgeMac/SelfTest.swift`、OpenSpec strict 10/10 和 `git diff --check` 通过。没有运行 Mac ScreenBridge self-test、没有屏幕采集或 Xcode app build；dist bundle/授权门槛保持原状，所有真实 4K、高刷、AV1 和热稳定任务仍 pending。
