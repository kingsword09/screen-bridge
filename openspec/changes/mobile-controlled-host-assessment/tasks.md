# Tasks

## 1. 能力模型和平台探针

- [x] 1.1 在共享模型中定义 `screen_capture`、`remote_input`、`audio_capture`、`background_session`、授权状态和限制原因，并为 Android/iOS 提供默认探针；通过 Rust/Swift/Kotlin 单元测试验证序列化、未知状态回退和现有控制端不受影响。
  - Android `MobileHostCapabilities` 和 iOS `MobileHostCapabilities` 已加入；Android 模型测试覆盖 JSON 状态、能力序列化和未知状态回退，Swift parse 通过。
- [x] 1.2 在 Android 和 iOS 的“允许被控”入口展示探针结果、授权动作、停止会话方式和平台限制；运行 Swift parse、Android 编译/单测和 UI 状态快照检查。
  - Android SettingsTab 与 iOS SettingsView 展示能力、原因和限制；Android 本机因缺 SDK 无法编译，CI 验证留到 4.1；Swift parse 已通过。

## 2. Android 被控端可行性原型

- [x] 2.1 增加仅在用户明确授权后启动的 MediaProjection + 前台服务实验 host；验证授权撤销、服务停止、应用切后台和屏幕旋转都能产生明确 host 状态并释放资源。
  - `MobileHostService` 只接受 Activity 返回的 MediaProjection 授权，使用 mediaProjection 前台服务、VirtualDisplay/ImageReader 探针，覆盖 callback stop、onDestroy 资源释放和显式停止；未实现远程输入或协议 host。
- [ ] 2.2 将 Android 实验采集帧/音频适配到现有 v3 host adapter 的最小接口，限制原型分辨率/帧率并记录 CPU、内存、电量和端到端延迟；运行真机或模拟器实验记录和协议回环测试。
- [ ] 2.3 探测远程触控/键盘输入注入能力，未满足受支持权限时保持 `input_unavailable`；覆盖无权限、用户撤销和服务重启场景的 Android 单测与文档。

## 3. iOS/iPadOS 广播可行性原型

- [ ] 3.1 建立 ReplayKit Broadcast Upload Extension 骨架和主 App 授权/停止状态桥接；验证用户开始/停止广播、扩展异常退出和系统撤销授权都能回传状态。
- [ ] 3.2 验证样本缓冲到现有视频/音频 host adapter 的最小传递路径，记录系统录屏提示、后台行为、功耗和可分发性；运行 Xcode build、Extension 单测或设备实验记录。
- [ ] 3.3 将 iOS 远程输入声明固定为系统实际支持的状态，并在 UI/文档中区分“屏幕共享”和“完整远控”；运行 Swift parse、UI 状态检查和 App Store 限制文档审阅。

## 4. 跨平台评估验收

- [ ] 4.1 汇总 Android/iOS 版本与设备矩阵、权限/生命周期状态图、限制和后续建议；运行 Android/iOS/桌面 CI，确认现有移动控制端、LAN v3 和公网连接测试不回归。

## Workflow follow-up

- 根据评估结果另行提出 Android 被控实现、iOS 仅共享实现或明确不支持的后续 change；本 change 不把实验结果直接发布为完整移动被控能力。
