# Tasks

## 1. 能力模型和平台探针

- [x] 1.1 在共享模型中定义 `screen_capture`、`remote_input`、`audio_capture`、`background_session`、授权状态和限制原因，并为 Android/iOS 提供默认探针；通过 Rust/Swift/Kotlin 单元测试验证序列化、未知状态回退和现有控制端不受影响。
  - Android `MobileHostCapabilities` 和 iOS `MobileHostCapabilities` 已加入；Android 模型测试覆盖 JSON 状态、能力序列化、未知状态回退，并将当前未集成的远程触控与通用键盘注入分别报告为 unsupported；Swift parse 通过；Android CI run [48721128849](https://github.com/kingsword09/screen-bridge/actions/runs/48721128849) 和 iOS CI run [48721135634](https://github.com/kingsword09/screen-bridge/actions/runs/48721135634) 通过。
  - 外部参考：只读评估 `KUkuvm/kuku-remote` commit `261b42e`。Android agent/full 使用显式 AccessibilityService 手势派发，但该项目自身将普通非 root 硬件键盘注入报告为 unsupported；iOS ReplayKit extension 处理视频样本，而 iOS 输入派发代码未见实际事件注入。仓库是 AGPL-3.0-only，因此只参考 API/架构，不复用代码。
- [x] 1.2 在 Android 和 iOS 的“允许被控”入口展示探针结果、授权动作、停止会话方式和平台限制；运行 Swift parse、Android 编译/单测和 UI 状态快照检查。
  - Android SettingsTab 与 iOS SettingsView 展示能力、原因、授权按钮、系统停止方式和限制；Android/iOS CI 构建通过。

## 2. Android 被控端可行性原型

- [ ] 2.1 增加仅在用户明确授权后启动的 MediaProjection + 前台服务实验 host；验证授权撤销、服务停止、应用切后台和屏幕旋转都能产生明确 host 状态并释放资源。
  - `MobileHostService` 只接受 Activity 返回的 MediaProjection 授权，使用 mediaProjection 前台服务和 VirtualDisplay；系统撤权会回报停止原因，显式停止会清理资源，并拒绝重复启动。真实设备的授权撤销、后台和旋转生命周期仍待验收。
- [ ] 2.2 将 Android 实验采集帧/音频适配到现有 v3 host adapter 的最小接口，限制原型分辨率/帧率并记录 CPU、内存、电量和端到端延迟；运行真机或模拟器实验记录和协议回环测试。
  - 已实现独立 Android Agent flavor 的 MediaProjection→MediaCodec H.264 Annex-B→v3 host adapter。Rust loopback 覆盖 PAKE/HelloAck、分片视频、UDP ping/pong、view-only notice、错误密码拒绝，以及人为丢弃视频分片后的加密 NACK 修复。音频采集/转发仍未实现；真机采集/编码、CPU、内存、电量和端到端延迟尚未测量，因此任务仍未完成。
- [x] 2.3 将 Android `remote_touch` 与 `remote_keyboard` 分开探测；当前构建未集成 AccessibilityService 时触控保持 `unsupported`，普通非 root 通用硬件键盘保持 unsupported；覆盖无权限/用户撤销场景的 Android 单测和权限文档。
  - Agent 探针把触控和键盘分别报告为 unsupported，并分别说明原因；模型测试覆盖 Agent/controller 两种输入边界。`MobileHostLifecycle` 将拒绝授权、系统撤权和用户显式停止分别映射到停止状态，相关单测通过。权限说明见 [Android Agent 权限与生命周期](../../../mobile/android/AGENT-PERMISSIONS.md)。GitHub Actions run [48813831337](https://github.com/kingsword09/screen-bridge/actions/runs/48813831337) 通过 controller/agent 单测、两个 flavor APK 构建和合并 manifest 权限检查。

## 3. iOS/iPadOS 广播可行性原型

- [ ] 3.1 建立 ReplayKit Broadcast Upload Extension 骨架和主 App 授权/停止状态桥接；验证用户开始/停止广播、扩展异常退出和系统撤销授权都能回传状态。
  - Broadcast Upload Extension 骨架、系统 picker 和 `UIScreen.isCaptured` 状态探针已加入；CI 只证明工程可构建，真实设备开始/停止/异常生命周期仍未验证。
- [ ] 3.2 验证样本缓冲到现有视频/音频 host adapter 的最小传递路径，记录系统录屏提示、后台行为、功耗和可分发性；运行 Xcode build、Extension 单测或设备实验记录。
- [x] 3.3 将 iOS 远程输入声明固定为系统实际支持的状态，并在 UI/文档中区分“屏幕共享”和“完整远控”；运行 Swift parse、UI 状态检查和 App Store 限制文档审阅。
  - iOS 能力模型将 remote_input/audio_capture 置为 unsupported，SettingsView 明确屏幕广播与完整远控边界；Swift parse 和 iOS CI 构建通过。

## 4. 跨平台评估验收

- [ ] 4.1 汇总 Android/iOS 版本与设备矩阵、权限/生命周期状态图、限制和后续建议；运行 Android/iOS/桌面 CI，确认现有移动控制端、LAN v3 和公网连接测试不回归。

## Workflow follow-up

- 根据评估结果另行提出 Android 被控实现、iOS 仅共享实现或明确不支持的后续 change；本 change 不把实验结果直接发布为完整移动被控能力。
- 真机/模拟器和 Xcode 接手环境要求及当前证据见 [跨设备验收交接](../../../docs/handoff-device-validation.md)。
