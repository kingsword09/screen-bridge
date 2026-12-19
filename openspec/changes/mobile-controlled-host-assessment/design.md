# Design

## Context

See proposal.md - Why. 当前 Android App 已有控制端会话、文件传输和连接前台服务，但没有 MediaProjection、AccessibilityService 或被控端 host 生命周期。iOS App 已有控制端和 Rust FFI，没有 ReplayKit Broadcast Extension，也没有系统允许的远程输入注入通路。桌面 host 的采集、编码、输入和权限模型不能直接移植到移动系统。

## Goals / Non-Goals

**Goals:**

- 产出 Android/iOS 的能力矩阵、权限矩阵、生命周期图和分发限制记录。
- 以最小原型验证 Android 视频采集与 iOS ReplayKit 广播链路能否向现有 v3 host 适配层提供视频数据；音频继续按独立能力声明，当前原型不实现音频采集/发送。
- 把“屏幕共享”和“输入注入”作为独立能力，防止平台只能共享画面时误报为完整远控。
- 为 UI 提供稳定的能力状态和失败原因模型，供后续原型或明确的不可用提示复用。

**Non-Goals:**

- 本 change 不实现完整 Android/iOS 被控端，不修改现有 v3 线协议。
- 不绕过 iOS 的系统输入、安全提示、录屏指示或 App Store 政策。
- 不把 Android root、厂商私有 API 或未审查的 Accessibility 自动化当作通用产品能力。
- 不承诺移动端在锁屏、后台或系统终止后保持桌面级会话。

## Decisions

### 参考外部实现，但不复制其代码

已只读审阅 [`KUkuvm/kuku-remote`](https://github.com/KUkuvm/kuku-remote) 默认分支提交 `261b42e`（README 标记 Android 10+；仓库根许可证为 AGPL-3.0-only）。该项目把 Android controller 与 agent/full 拆成 flavor，agent/full 的 manifest 才包含 MediaProjection 前台服务和 AccessibilityService；capture 使用专用 HandlerThread、MediaCodec surface 编码，并在旋转时重配已有 projection。`AccessibilitySlotSynthesizer` 通过系统 Accessibility gesture API 合成多点触控，但其 agent host 对普通非 root 设备的通用硬件键盘注入明确返回 unsupported。这个区分应体现在 ScreenBridge 能力模型中：Android 触控与硬件键盘是不同能力，完整远控不能由“录屏成功”推出。ScreenBridge 当前能力探针因此把触控标为本版本未实现，把通用键盘注入标为 unsupported；未来要实现触控需显式申请 Accessibility 权限并单独审查 Play 分发政策。

该项目的 iOS Broadcast Upload Extension 将 ReplayKit 视频样本交给独立的 VideoToolbox 编码与共享内存环形缓冲；其发布能力矩阵未列 iOS agent flavor，且本次检查的 iOS `dispatch_input` 路径没有实际事件注入实现，虽然其权限状态方法返回了 input 可用。此处源码证据有矛盾，因此本 change 不依赖其 iOS 输入能力声明；ScreenBridge 把 iOS 远程输入标为 unsupported，只把 ReplayKit 作为屏幕广播通路参考。其 AGPL-3.0-only 代码不复制或链接；ScreenBridge 仅采用公开平台 API 的独立实现并保留 MIT 代码边界。

### 先做能力声明和平台探针，再实现媒体 host

能力状态由平台探针生成：`screen_capture`、`remote_input`、`audio_capture`、`background_session` 和 `distribution_constraints` 分开报告。选择这一模型，是因为 iOS 能够通过 ReplayKit 共享屏幕但不能提供通用远程输入；把它们合并成一个布尔值会导致 UI 和产品文档错误。

### Android 使用 MediaProjection + 前台服务作为可行路径

Android 原型只验证用户明确同意的 MediaProjection、前台服务生命周期和受支持的输入注入边界。触控能力只在显式启用并连接 AccessibilityService 后才可声明；通用非 root 硬件键盘注入默认保持 unsupported。采集由独立 host adapter 转换为现有 v3 视频帧接口；该 Android host 当前只发送 H.264 视频帧，HelloAck 保持音频、输入、剪贴板和文件能力关闭，也没有音频发送接口。因此 `audio_capture` 在当前原型固定报告 unsupported，不请求 `RECORD_AUDIO`，不把该接口描述成已验证音频路径。后续增加音频采集需另行设计授权、编码、协议传输和接收端播放验收。当系统撤销授权或服务停止时，adapter 发出 host error 并关闭会话。Accessibility 只作为用户可选择的系统权限，不自动启用，也不将其扩大为任意设备上的键盘注入。

### iOS 使用 ReplayKit Broadcast Extension 作为屏幕共享边界

iOS 原型采用 Broadcast Upload Extension 将系统提供的样本缓冲交给宿主 App 或共享容器；主 App 负责显示授权、广播状态和会话停止。由于系统不提供对任意 App 的远程鼠标/键盘注入，`remote_input` 默认报告为不支持。若未来只做“观看/共享屏幕”，仍复用同一能力模型，而不是伪造完整控制端。

### 能力结果必须进入现有 UI 状态而非隐藏在日志

移动端设置和“允许被控”页面展示能力、当前授权状态、失败原因和用户可执行动作；会话状态使用 `starting`、`authorized`、`streaming`、`input_unavailable`、`stopped` 等有限状态。这样平台限制可被验证，也不会让用户从“已连接”误判为完整双向控制。

## Risks / Trade-offs

- [系统版本和厂商 ROM 差异导致 Android 输入注入不一致] → 先把输入能力独立声明并提供设备/版本矩阵，不把实验成功扩大为通用支持。
- [ReplayKit 广播链路与主 App 生命周期复杂] → 先做独立 Broadcast Extension 样本流验证，明确停止、崩溃和用户撤销授权的状态转换。
- [移动端编码和网络功耗高] → 初始原型限制分辨率/帧率并记录 CPU、内存、电量和延迟；不直接承诺桌面端的 4K/高帧率预设。
- [应用商店和系统隐私提示限制产品文案] → 所有能力说明以系统公开 API 和审核规则为准，不能用“后台静默控制”等表述。

## Migration Plan

1. 增加共享能力状态模型和 Android/iOS 探针，只影响“允许被控”展示，不改变控制端连接。
2. 在 Android 建立可撤销的 MediaProjection/前台服务视频实验，并记录采集、媒体性能与生命周期结果；音频保持 unsupported。
3. 在 iOS 建立 ReplayKit Broadcast Extension 实验，验证样本缓冲传递和用户停止广播路径。
4. 根据实测结果决定后续是实现 Android 屏幕共享 host、实现 iOS 仅共享 host，还是把完整移动被控标为平台不支持；失败的实验可整体移除，不影响现有移动控制端。
