# ProRes 交互式远控评估与决策 v1.0

记录日期：2026-12-12。范围是桌面屏幕作为实时远控视频流传输；此评估不把文件剪辑、离线渲染或母版交付性能等同于交互式会话性能。

## 决策

**当前不采用 ProRes 作为 ScreenBridge 通用或默认的实时远控 codec。** ProRes 的帧内编码和面向后期制作的视觉保真度适合剪辑、母版及素材交换；但现有证据显示它的目标码率远高于实时远控常用量级，跨平台硬件解码覆盖也未建立，而且 Apple 对 ProRes 第三方实现实行按产品/工作流授权。当前产品已有 H.264/HEVC 的跨平台路径与 HEVC 4:4:4 选项；尚无同内容、同网络的 ProRes 对照数据证明它能带来足以抵消带宽、互通和授权成本的交互收益。

这是一项基于目标、公开规格和现有平台矩阵的 **no-go**，不是声称 ProRes 无法低延迟编码，也不是把 Apple 官方后期制作性能数据当作 ScreenBridge 的实测结果。本项目不新增 ProRes 实现、运行时协商值、依赖或许可证。

## 与远控目标的适配

| 方面 | 可确认的证据 | 对实时远控的含义 |
|---|---|---|
| 帧结构与图像用途 | Apple 将 ProRes 描述为高画质、高性能剪辑 codec；ProRes 各帧独立编码/解码（帧内编码），并支持多代解码/再编码工作流。 | 帧独立可减少跨帧参考依赖，但不能单独证明采集到显示的延迟更低；采集、编码排队、网络、解码和 present 仍共同决定交互延迟。 |
| 目标码率 | Apple 白皮书给出的目标值为：1080p29.97 的 ProRes 422 Proxy 约 45 Mbps、422 LT 约 102 Mbps、422 约 147 Mbps、422 HQ 约 220 Mbps、4444 约 330 Mbps、4444 XQ 约 500 Mbps。Apple 明确说明 VBR 码率还随 codec、画面内容、帧尺寸和帧率变化。 | 即使 Proxy 在该参考档也约为 45 Mbps；高保真/4:4:4 档更高。该表不是 ScreenBridge 的实测码率，也不能线性外推成 4K/60 码率。静止桌面可能降低 VBR 流量，但不能据此保证繁忙桌面、视频播放或高刷场景可用。 |
| 编码/解码性能 | Apple 描述 ProRes 为面向剪辑的快速 codec；白皮书中的多路 4K/8K 播放数据使用特定 Mac、Final Cut Pro、项目素材和软件版本。白皮书还指出 M1 Pro/Max 的媒体引擎有 ProRes 专用加速，M1 Max/Ultra 的测试展示了多路剪辑播放。 | 这些剪辑基准证明特定 Apple 硬件有较强 ProRes 媒体处理能力，不证明远控编码的首帧、p50/p95、CPU/功耗，也不覆盖 Windows、Android 或不同代 Apple 设备。当前项目没有 ProRes 延迟、功耗或质量对照实测。 |
| 硬件编码细节 | 当前 Apple SDK 提供 ProRes codec 类型和 VideoToolbox encoder 查询/配置 API；SDK 的 VideoToolbox 文档指出 ProRes 硬件 encoder 默认偏重速度而非质量。是否存在硬件 encoder 需在具体系统/设备上查询并创建会话验证。 | “有 codec ID”不等于该设备有实时硬编，更不等于已验证的低延迟 profile。不能从 SDK 暴露或 Final Cut Pro 性能表推导 ScreenBridge host 的帧时限。 |
| Apple viewer 覆盖 | Apple CoreMedia SDK 定义多个 ProRes codec 类型；Apple 白皮书记录部分 Apple Silicon 芯片具有专用 ProRes media engine。iOS SDK 也包含 ProRes 类型和面向文件导出的 ProRes preset。 | SDK/API 存在不等于全部 Mac、iPhone/iPad 都能实时解码 ScreenBridge bitstream。针对具体接收设备、像素格式、分辨率和帧率的硬件路径仍需运行时探测及实机持续测试。文件导出 preset 不是低延迟实时接收证明。 |
| Windows / Android viewer 覆盖 | Microsoft Media Foundation 的视频 subtype 清单列出 H.264、HEVC 等格式，但未列出 ProRes subtype；Android 平台格式清单定义常用 AVC/HEVC/VP8/VP9/AV1 等解码能力，未把 ProRes 列为平台必需支持格式。 | 当前没有可依赖的 Windows/Android 系统 codec 路径证据。第三方实现或媒体套件须另行证明许可、分发、硬件加速、延迟和设备覆盖，不能假设安装系统自带 decoder。 |
| 许可与发行 | Apple 白皮书称 Apple 已将 ProRes 授权给特定公司，用于指定产品和工作流；并警告未经授权的实现（白皮书举出 FFmpeg 及衍生实现）可能出现解码错误、性能下降、不兼容和不稳定，要求查阅授权产品/开发者信息。 | 把通用第三方 ProRes codec 加进 MIT 项目存在实际授权与分发审查成本。需要先确认目标产品、每个平台、SDK/二进制及应用商店分发均在授权范围内；开源实现可获取不代表可直接作为产品依赖。 |
| 特定工作流收益 | ProRes 422/4444 面向高质量后期、母版、视觉特效、图形合成及多代素材交换；4444/XQ 另支持高位深/alpha 用途。 | 若用户明确要远程审看或操作 ProRes 时间线，潜在收益是素材/画面保真与剪辑工作流一致性。但 ScreenBridge 传输的是屏幕合成帧而非原始时间线素材，alpha、RAW、母版及多代编码收益通常不会原样保留在桌面截图流里。该特定用户需求尚未有需求调查或体验实测证据。 |

## 对当前实现的影响

- 当前 v3 codec 协商仅承载 H.264/HEVC；ProRes 不可由本地 CoreMedia 常量、VideoToolbox 可用性或文件导出 preset 宣称为已支持。
- HEVC 4:4:4 已是当前文本/细节保真路径之一。ProRes 4:4:4 的画质、码率、端到端延迟、硬件占用和与 HEVC 4:4:4 的可感知差异尚无 ScreenBridge 同条件对照。
- 现有 ScreenBridge 用户可选码率范围和网络自适应针对当前 H.264/HEVC 会话；把 ProRes 加入协商还需设计 profile/像素格式、码率上限、帧切分、viewer 可用性拒绝、互通和降级行为，不能只新增一个枚举值。
- 远程剪辑是否需要 ProRes 直传，应与“远程查看剪辑软件 UI”分开评估。前者传递媒体源素材，属于文件/素材工作流；后者传递编码后的桌面画面，不能因源项目用 ProRes 就推断屏幕流也应采用 ProRes。

## 重新打开决策的门槛

只有出现明确的远程后期制作需求，并能在公开、可分发且获授权的 encoder/decoder 路径上，为每个声明支持的平台完成目标设备实测，才重新评估。测试需使用同一动态内容、分辨率、帧率、显示模式和有线网络，对照 HEVC（包括适用时的 4:4:4）与 ProRes，测量首帧、逐帧编码/解码耗时、实际收帧/显示帧、p50/p95 交互延迟、VBR 流量峰值/平均值、CPU/GPU、功耗和持续热状态；Windows、Android 和各代 Apple 硬件须分别记录。缺失数据标为未测，不以 Apple 剪辑基准或 loopback 代替。

如未来申请新的 ProRes 实现 change，该 change 还需附 Apple 授权范围确认、第三方 codec 许可证/SBOM、目标平台发行说明、协商及 fail-closed 设计；上述条件满足也只是重新进入技术评估，不自动批准默认采用。

## 来源

资料于 2026-12-12 查阅；平台能力随 OS、SDK、芯片和授权范围变化，实施时需复查。

- Apple, [Apple ProRes White Paper (April 2022)](https://www.apple.com/final-cut-pro/docs/Apple_ProRes.pdf)：授权实现说明（第 4 页）、codec 目标码率与用途（第 5–7 页）、特定 Apple Silicon 剪辑播放测试及编码/解码讨论（第 15–17 页）。
- Apple Support, [Apple ProRes and ProRes RAW Authorized Products](https://support.apple.com/en-us/118584)：授权产品、开发者与许可信息入口。
- Apple Developer, [CoreMedia](https://developer.apple.com/documentation/coremedia) and [VideoToolbox](https://developer.apple.com/documentation/videotoolbox) framework overviews; installed Xcode 26.2 SDK headers `CoreMedia.framework/Headers/CMFormatDescription.h`, `VideoToolbox.framework/Headers/VTVideoEncoderList.h`, and `VTCompressionProperties.h` define ProRes codec identifiers, encoder enumeration/hardware metadata, and the speed-priority property. 此处引用 API 的存在，不作为具体型号性能证据。
- Microsoft Learn, [Video Subtype GUIDs](https://learn.microsoft.com/en-us/windows/win32/medfound/video-subtype-guids)：Media Foundation 系统 subtype 清单；清单没有列 ProRes，不据此断言任何第三方 decoder 都不存在。
- Android Developers, [Supported media formats](https://developer.android.com/media/platform/supported-formats)：Android 平台必需/常见媒体格式及设备可选能力说明；该清单未定义平台必需的 ProRes decoder。
- Apple Developer, [AVAssetExportSession](https://developer.apple.com/documentation/avfoundation/avassetexportsession)：ProRes export preset 属于文件导出能力，不证明实时采集/网络流解码能力。
