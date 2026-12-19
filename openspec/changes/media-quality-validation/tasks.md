# Tasks

## 1. 基准矩阵与测量记录

- [x] 1.1 盘点可用 Windows/macOS host 与 viewer 硬件、显示器、系统/驱动、codec 和网络接口；新增带版本的测试矩阵模板及 unsupported/skipped 标注规则，并用一份现有 self-test 报告验证模板。
  - 模板与填写规则见 [媒体设备矩阵与测量记录 v1.0](device-matrix-v1.md)，其中包含一次 `tools/selftest-mac.sh 2` 的脱敏记录。当前可用设备为 Mac14,3 / Apple M2、macOS 27.2.1 和 DELL U2520DR 3840×2160@60；Windows host/viewer、高刷屏及物理 LAN/Wi-Fi 实测当前未取得。loopback 样例 status 为 `fail`：视频/HEVC 指标可观测，但文件安全连接测试因缺少当前会话密码失败；明确不计为跨设备或媒体验收通过。`unsupported`、`skipped`、`pending` 和 `blocked` 的含义及不得计为通过的规则已写入模板。
- [x] 1.2 审阅 Mac self-test、Windows encoder/decoder telemetry、viewer 统计和 `--headless` 输出；定义统一测量格式，覆盖请求/协商的分辨率、FPS、codec、首帧、编码耗时、实际收帧/显示帧、丢帧、端到端 p50/p95、流量、CPU/GPU/内存、功耗与热状态。不可观测指标必须标为未测，不得估算；增加 schema/parser 测试和脱敏样例。
  - 源码语义、区间统计与不可直接观测项见 [统一媒体测量方法 v1.0](measurement-methods-v1.md)；机器格式见 [measurement-report-v1.schema.json](measurement-report-v1.schema.json)，脱敏 Mac loopback 样例见 [samples/mac-selftest-4k60-v1.json](samples/mac-selftest-4k60-v1.json)，标准库 parser 为 [`tools/media_report.py`](../../../tools/media_report.py)。JSON Schema 与 parser 的必填指标通过测试保持同步；样例将整场逐帧 e2e p50/p95 标为 `unmeasured`，另列 SelfTest 的 500 ms 区间摘要，不冒充 session 分位数。`python3 -m unittest discover -s tools -p 'test_media_report.py' -v` 8 项通过；样例 parser 校验、JSON 语法、OpenSpec strict 和 diff check 通过。此项只增加报告校验，不改变正常会话或运行时采样。
- [x] 1.3 只为报告缺少的测量项增加可选 machine-readable benchmark 输出，不改变正常会话默认行为；用测试验证单位、缺项、隐私脱敏和报告解析。
  - 新增 [`tools/media_benchmark.py`](../../../tools/media_benchmark.py)，仅显式调用时运行现有 Mac self-test 或离线转换其 stdout/JSONL；可指定现有 `--app` 路径，不构建、复制或重签名。正常会话不导入/调用该脚本。输出符合 v1 JSON Schema，并由现有 parser 校验；协议未观测值继续以 `unmeasured` 写入。stdout/telemetry 读取只选择第一次有媒体 interval 的 session，且不输出 peer/主机身份、地址、凭据或原始日志；遇到 resize 后按首个稳定 profile 截止。exit 2 会持久化 `skipped` report 并保留原退出码。`tools/test_media_benchmark.py` 覆盖单位、缺项、未测、脱敏、profile 变化、fresh-run 过滤、parser round-trip 与 exit-2 持久化；两个 media report/benchmark 测试文件共 17 项通过。用户已给予 Mac 屏幕录制授权；当前测试 bundle 与已授权身份尚未对应，self-test 被跳过，最新导出如实标 `skipped`，不复用此前 telemetry。
  - 2026-12-14T12:48Z 校准请求/协商 codec 的报告来源：self-test 现在逐次明确输出请求为 H.264、HEVC 或 auto；离线旧 stdout 未记录请求时填 `unmeasured`，不从协商 codec 倒推。partial `session_start` 不再被提升为完整 negotiated profile，HEVC 4:4:4 不再重复添加 `_444`。统一报告 parser 拒绝 NaN/Infinity。新增 fixture 覆盖上述边界；全量 tools 167项通过，connectivity 53项、SelfTest Swift parse、OpenSpec strict10/10与diff-check通过。本轮没有重跑 ScreenBridge self-test 或 Xcode app build，目标设备测量仍按2.1–2.4 pending。

## 2. 真实设备 4K 与高帧率验收

- [ ] 2.1 在真实设备运行 4K@60 基线，测试可用的 H.264/HEVC 协商组合；逐次记录 host/viewer 型号、显示模式、协商分辨率/FPS/codec、首帧、编码/解码耗时、丢帧、流量、资源及热状态。硬件不支持的组合明确标记 unsupported 或 skipped，不计为通过。
  - 本轮新增 Mac14,3/M2 3840×2160@60 的离屏 VideoToolbox H.264/HEVC 单轮吞吐边界检查，报告见 [4K@60 离屏记录](evidence/m2-codec-offline-4k60-2026-12-13.md)：120帧合成内容编码/解码完成，编码吞吐36.09/30.30 frames/s；不含 ScreenBridge、真实桌面采集、viewer、网络或物理显示，不能满足本项真实host/viewer要求，故2.1仍未勾选。
  - 2026-12-13 `system_profiler` 确认当前连接的 DELL U2520DR 面板像素为3840×2160，macOS活动缩放模式为1920×1080@60Hz。当前桌面有真实4K/60面板，但没有有效 ScreenBridge host/viewer 自测和流协商结果；该硬件盘点不替代2.1验收。
- [ ] 2.2 在真实桌面 host/viewer 测试各设备支持的最高刷新档，至少评估 1440p@120/144 与 1080p@144；记录请求和实际 FPS、编码器/解码器、延迟及网络条件，不将单一 GPU 结果泛化到其他设备。
- [ ] 2.3 对选定的 4K/高刷 host profile 运行 30 分钟持续会话，记录热降频、FPS/延迟漂移、内存增长、编码失败/恢复与供电状态；有线基线、Wi-Fi 和公网场景分别建档。
- [ ] 2.4 为新增 telemetry/benchmark 行为补充针对性回归测试，运行 Mac self-test 与可用 Windows/macOS 构建测试，并将脱敏的真实设备矩阵和报告附入 change。
  - 本轮修正 `SelfTest.swift` 的缺授权分支：只检查 `CGPreflightScreenCaptureAccess()` 并返回 skipped，不再调用 `CGRequestScreenCaptureAccess()`；`tools/selftest-mac.sh`默认只使用`/Applications/ScreenBridge.app`，缺失时在启动程序前exit2。授权bundle缺失时的本轮fresh-run记录见[脱敏JSON](samples/mac-selftest-2026-12-13-no-authorized-bundle.json)，由`tools/media_report.py`校验通过，所有媒体指标为`unmeasured`，没有复用旧telemetry。Mac release build通过。当前获准路径缺失，故没有运行媒体捕获；Mac self-test与真实桌面矩阵仍待bundle恢复后验收，2.4保持未勾选。
  - `tools/codec_offline_probe.py`新增显式`4k60` profile与codec选择，固定40Mbit/s请求、120帧/2秒，hash采用分块读取避免将4K原始数据整体载入内存；4K profile默认一轮以限制临时I/O。H.264/HEVC实际本机短测及限制见[4K报告](evidence/m2-codec-offline-4k60-2026-12-13.md)。`tools/test_codec_offline_probe.py`现12项通过，覆盖profile分辨率/帧数、动态报告帧数与codec命令行、profile轮数默认值。该本机离屏工作不替代本项要求的Mac self-test、Windows测试和真实设备矩阵，2.4保持未勾选。
  - 2026-12-14 使用现存 `dist/ScreenBridge.app` 再跑 `tools/media_benchmark.py --selftest --seconds 2`；bundle 可执行，但其签名为 ad-hoc，实际 self-test 在 `CGPreflightScreenCaptureAccess()` 拒绝后返回 2，未启动 host、未采集屏幕或复用旧 telemetry。新[脱敏报告](samples/mac-selftest-2026-12-14-dist-bundle.json)由 `tools/media_report.py` 校验通过，全部媒体指标为 `unmeasured`；执行前已有的 self-test 日志与 telemetry 在执行后按 SHA-256 原样恢复。当前面板像素为3840×2160，活动 UI 缩放模式1920×1080@60Hz；硬件盘点不等于 ScreenBridge 4K 会话。授权 bundle、实际媒体路径、Windows runner 与真实设备矩阵仍缺，2.1和2.4保持未完成；复核见[2026-12-14媒体路线图](evidence/media-roadmap-2026-12-14.md)。
  - 2026-12-14 本地补跑 `test_media_report.py` 8项、`test_media_benchmark.py` 10项及 `test_codec_offline_probe.py` 12项，合计30项通过；Mac client Rust 单测26/26与release build通过，Windows GNU Zig/LLVM client `cargo check` 和 `cargo check --tests` 通过（测试源仅编译、未在Windows运行）。新增报告工具覆盖并未改变 4K/高刷真实桌面缺测事实；没有重新启动 self-test，因为授权 bundle 仍缺失，2.1、2.2、2.3、2.4、3.2继续 pending。
  - 2026-12-14 本轮复跑当前测量与离线 codec 工具回归：`test_media_report.py` + `test_media_benchmark.py` 共21项、`test_codec_offline_probe.py` 12项全部通过。该验证只覆盖报告/离线探针逻辑；未再次启动因 Screen Recording preflight 会被拒绝的 Mac self-test，也未运行屏幕采集、编码会话或真实设备对照。4K@60、1440p/1080p高刷、30分钟热稳定与AV1真机比较仍 pending，未将 fixture 或离线结果标为实测。
  - 2026-12-14T17:22Z（上海时间12-15 01:22）本轮复跑 `test_media_report.py` 9项、`test_media_benchmark.py` 12项、`test_codec_offline_probe.py` 12项，共33项通过；Mac desktop release viewer 测试29/29通过。`/Applications/ScreenBridge.app` 当前不存在，因此在屏幕授权门禁前调用 `tools/media_benchmark.py --selftest --seconds 2` 返回 exit 2 并生成新的[脱敏 skipped 报告](samples/mac-selftest-2026-12-15-unavailable-app.json)；报告经 `media_report.validate_report` 校验，29项媒体指标均为 `unmeasured`，没有启动 app、请求授权或采集屏幕。该结果只证明缺包时安全跳过和报告脱敏，不是 Mac self-test 或设备验收；授权 bundle、实际媒体会话与真实设备矩阵缺失，2.4保持未完成。
  - 2026-12-14T23:01Z 当前 `dist/ScreenBridge.app` 存在但屏幕录制 preflight 未通过；`python3 tools/media_benchmark.py --selftest --app dist/ScreenBridge.app --seconds 2` 返回 exit 2，生成[当前脱敏 skipped 报告](samples/mac-selftest-2026-12-15-current.json)。报告 recorded_at、host/viewer/display/请求4K@60元数据与29项 `unmeasured` 指标均通过 `media_report.validate_report`；未运行媒体路径、未读取旧 telemetry、未启动真实捕获。App executable SHA `9b3f02a27013796e8427d95c442305baad22a8f1d5d60830e44567be10ed3411`，benchmark/report 脚本哈希见报告复验记录；2.1/2.4仍不能勾选。
  - 2026-12-14T19:30Z 只读调用 `system_profiler` 与 CoreGraphics 枚举当前 Mac14,3 / DELL U2520DR 显示模式：活动为1920×1080@60Hz，可列出3840×2160@60、2560×1440@60及1080p@60，最高枚举刷新率60Hz；未列出120/144Hz模式。详见[当前显示模式盘点](evidence/current-mac-display-modes-2026-12-14-1930z.md)。本机显示器因此不能执行2.2要求的1440p@120/144或1080p@144测试，但不能据此将产品路径标unsupported；4K@60也只是可枚举显示模式，尚无ScreenBridge真实host/viewer流、吞吐或物理呈现证据，2.1/2.2继续pending。

## 3. AV1 与 ProRes 决策

- [x] 3.1 调研 AV1 在 Windows、macOS 与移动 viewer 的编解码 API、硬件覆盖、最低系统/GPU、低延迟模式、profile/bit-depth 兼容性、依赖许可证、打包和专利/分发约束；形成带来源的 host-to-viewer 支持矩阵。
  - 研究矩阵见 [AV1 Host-to-Viewer 可行性矩阵 v1.0](av1-host-viewer-matrix-v1.md)，按 Windows、macOS、Android、iOS 的 host/viewer 路径分开记录 API 标识与实际设备能力发现；未知的最低 OS/GPU、hardware encoder/decoder、profile/level、低延迟与性能项明确标为设备级未验证。覆盖 Main8/Main10 4:2:0 候选、OS codec 枚举、软件依赖许可证/SBOM、AOMedia Patent License 和分发限制，并明确该调研不启用运行时 AV1。引用官方 Apple、Microsoft、Android、AOMedia 文档，2026-12-12 核验链接；`openspec validate media-quality-validation --strict` 与针对新增文件的 `git diff --check` 通过。
- [ ] 3.2 在可用的兼容真机上以同一内容和网络测量 AV1 相对 H.264/HEVC 的画质、码率、首帧/编码/解码延迟、CPU/GPU 与功耗；缺失硬件的路径保留未测，并产出 go/no-go 决策。该任务不把 AV1 加入运行时协商。
  - 2026-12-14T17:57:39Z（上海时间12-15 01:57）补充 Mac14,3/M2 离屏 4K@60 同内容比较：[机器报告](evidence/m2-codec-offline-4k60-2026-12-15.json)与[说明](evidence/m2-codec-offline-4k60-2026-12-15.md)。FFmpeg testsrc2 合成120帧/2秒、YUV420P、请求40 Mbit/s、每codec一轮；H.264/HEVC强制VideoToolbox硬编、AV1用SVT-AV1软件编/Libdav1d解。实际payload约40.83/40.70/42.60 Mbit/s，PSNR 41.83/41.77/39.84 dB，SSIM 0.992698/0.993464/0.987811。AV1请求preset13实际映射到11，日志报告maxrate因TPL关闭被忽略；单轮合成结果不等于等质量率失真曲线或ScreenBridge实时FPS。逐帧延迟、viewer/物理显示、GPU/功耗、热状态、跨端/移动硬件支持均未测，报告保持 `task_3_2_complete=false` 与 `runtime_av1=no-go-pending-target-device-evidence`，3.2不勾选。
  - 2026-12-14T23:17Z 以当前源码重跑同一 Mac14,3/M2 4K@60 离屏对照：H.264 硬件 40.83 Mbit/s、PSNR41.83、SSIM0.992698、编码43.75fps；HEVC硬件40.62 Mbit/s、PSNR41.78、SSIM0.993483、编码62.00fps；AV1软件42.60 Mbit/s、PSNR39.84、SSIM0.987811、编码35.16fps，AV1请求preset13实际映射11。最新机器报告与说明见[m2-codec-offline-4k60-2026-12-15-current](evidence/m2-codec-offline-4k60-2026-12-15-current.md)。该结果仍是2秒/120帧 synthetic input，无viewer/网络/物理显示/逐帧延迟/GPU/功耗/热稳定/跨端硬件；运行时AV1维持no-go，3.2不勾选。
- [x] 3.3 评估 ProRes 用于交互式远控时的编码/解码延迟、码率、资源功耗、硬件覆盖和剪辑工作流收益；形成采纳或不采纳的证据记录，不添加 ProRes 实现或依赖。
  - 评估与 no-go 记录见 [ProRes 交互式远控评估与决策 v1.0](prores-interactive-decision-v1.md)：Apple 公开目标码率、其剪辑硬件测试的适用边界、跨平台系统 API 覆盖缺口、专项授权要求及本项目 HEVC 4:4:4 替代路径均有来源和明确未测项；没有把剪辑基准称为 ScreenBridge 性能证据。由于缺少同条件远控收益证据且通用跨平台分发/授权路径未建立，当前不把 ProRes 纳入实时远控；不添加实现或依赖。`openspec validate media-quality-validation --strict` 与针对新增文件的 `git diff --check` 通过。

## 4. 路线图与证据收尾

- [x] 4.1 根据已验证设备结果更新 README 与 codec 决策记录，列出真实 4K/高帧率表现、平台限制、AV1/ProRes 结论和未覆盖硬件；运行 OpenSpec strict 与 `git diff --check`。
  - [2026-12-13 媒体路线图快照](evidence/media-roadmap-2026-12-13.md)已将当前真实Android→Mac LAN样本与桌面4K/高刷分开，明确4K@60跨设备数据缺失、1440p/1080p高刷未测、AV1设备级对照pending及ProRes no-go；README与change入口已更新。该文档任务不代表2.1/2.2/2.3/3.2设备验收完成。`openspec validate --all --strict` 最新复验10项通过，`git diff --check` 通过。

## Workflow follow-up

- AV1 或 ProRes 决策为 go 后，另开实现 change 处理 codec negotiation、fallback、依赖/许可证及跨平台互通；本 change 不改线上会话协议或默认 codec。
- 真实设备、持续热/功耗测试和目标 host/viewer 组合属于验收门槛。CI、loopback 与 simulator 只能证明构建、协议或测量工具行为，不能替代这些设备结论。
