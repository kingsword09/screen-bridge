# 2026-12-14 iOS 广播状态桥接本地复验

本记录绑定 dirty 工作树 HEAD `abc37f2`，只验证主 App 对 Broadcast Extension 快照的状态解释、一次性凭据清理策略、VideoToolbox fixture 和 Simulator build。它不代表 ReplayKit 真机广播、扩展系统崩溃实测、签名分发或跨设备收流验收。

## 状态解释与凭据清理

新增纯函数 `BroadcastHostRefreshDisposition.resolve`，将当前配置与 extension 快照映射为 waiting、active、stopped、failed、extensionLost 或 expired：

- 配置新鲜、尚无本会话快照时，保留一次性 Keychain 凭据，供用户稍后在 ReplayKit 系统 picker 中启动扩展。
- 同 session 的 authorized/streaming/paused 快照只有双时钟心跳仍新鲜时才表示 active。心跳失联后进入 extensionLost，关闭 prepared 状态并清理尚未消费的凭据。
- matching stopped/failed 终态和过期配置均清理该 session 的一次性凭据；其他 session 的旧快照不能清理当前新配置凭据。
- 活跃广播即使跨过两分钟的准备窗口，只要 session heartbeat 仍新鲜，仍判为 active；准备窗口不限制正在运行的广播。

`BroadcastHostController.refresh()` 已接入该决策；系统启动仍只由用户操作 ReplayKit picker 发起。扩展不再响应、广播结束或系统撤销时，主 App 在下一次刷新中会显示失联/停止状态并清理残留凭据。该行为是由状态模型推导的清理逻辑，尚未用实际 ReplayKit 系统进程崩溃或撤权实验触发。

## 验证与边界

| 检查 | 结果 | 范围 |
|---|---|---|
| `tools/test-ios-broadcast.sh` | 51 checks 通过 | 包含 H.264/VideoToolbox fixture 与 host fixture；另新增9项覆盖准备等待、活跃/暂停、失联、终止、无效状态文件、过期、session 隔离及长会话。未调用 ReplayKit、Keychain、系统 picker 或真实 host。 |
| `tools/build-ios.sh` | BUILD SUCCEEDED | 使用 Rust stable 生成 device 与 simulator 静态库/xcframework，并构建 Xcode 26.2 iOS Simulator App 与 Broadcast Extension；未签名、未安装、未启动广播。 |
| Rust toolchain wrapper | 已修正 | 此机器的普通 `cargo` 命令指向 nightly，但 nightly 未安装 iOS targets；`tools/build-ios-ffi.sh` 现在显式运行 `cargo +stable rustc`，与 iOS CI stable toolchain 和本机已安装的 `aarch64-apple-ios` / `aarch64-apple-ios-sim` targets 一致。 |

当前没有 App、Extension、App Group 和共享 Keychain 匹配的 Apple Development 签名/Profile，故未安装 iPhone 12，也未调用系统 ReplayKit picker。3.1/3.2 仍需要实机开始/停止、系统撤权、扩展异常退出、后台、功耗和真实 v3 host 收流证据；本地51项检查与 Simulator build 不能替代这些条件。

## 2026-12-14T12:34Z 有界正常关闭跟进

复核发现 `broadcastFinished()` 原先只异步调用 pipeline `stop()` 后立即返回；ReplayKit 扩展若在队列完成 host 关闭和 stopped 快照前退出，主 App 只能等心跳变旧后显示 extensionLost。现增加 `BroadcastVideoPipeline.stopAndWait(timeoutSeconds:)`，超时上限为10秒、默认5秒；正常 `broadcastFinished()` 等待最多5秒，使 host listener 停止和终态快照写入有机会完成。若超过期限，方法返回 false，调用方不无限阻塞；扩展被系统更早结束仍可能只留下 stale heartbeat。

验证：`tools/test-ios-broadcast.sh` **55 checks 通过**，含确定性阻塞 video queue 场景，验证 deadline 未完成时返回 false、解除阻塞后等待成功、host 已停止、随后无法重开；该 harness 使用 VideoToolbox 与 fixture host，不调用 ReplayKit 生命周期回调、没有真机网络 listener。`xcrun swiftc -parse` 对 `BroadcastVideoPipeline.swift` 和 `BroadcastUploadHandler.swift` 通过，`git diff --check` 通过。本轮未运行完整 Xcode App/Extension 构建（主机剩余约19 GiB，避免大型构建及缓存清理）。该实现改善正常关闭竞态，但不能替代 ReplayKit 真机开始/停止、系统撤权、扩展异常退出、签名或收流验收；3.1/3.2仍 pending。
