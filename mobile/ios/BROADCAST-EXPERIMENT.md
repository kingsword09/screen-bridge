# iOS 屏幕广播原型

当前路径是用户通过 ReplayKit 系统按钮开始广播后，Broadcast Upload Extension 接收视频样本，经 Core Image 等比缩放及 VideoToolbox H.264 编码，再发送至现有 v3 视频 host adapter。主 App 不持有媒体流，也不要求自身在后台持续运行。最长边 1280、最短边 720、最高 30 fps、目标 4 Mbit/s；旋转后的画面缩放到本次会话固定尺寸，暂停会关闭编码器和监听服务，恢复后的首个样本重新建立媒体路径。

这是视频共享实验。音频样本被忽略，HelloAck 不声明音频、输入、剪贴板或文件功能；不提供远程触控或键盘。实际系统广播、后台、锁屏、扩展被杀、功耗和 App Store 分发均未验收，OpenSpec 3.1/3.2 保持未完成。

## 启动、停止和凭据

1. 主 App 输入本次广播密码并点“准备屏幕广播”。主 App 将两分钟有效的非敏感会话 ID/端口/时间写入 App Group，把密码写入同设备、解锁可读的共享 Keychain。配置写入不会启动编码、监听或录屏。
2. 用户通过 ReplayKit 系统界面选择 ScreenBridge 并开始广播。扩展验证准备期限后读取并删除 Keychain 项，之后才接收视频并建立监听；凭据不进入 App Group 文件、UserDefaults、setupInfo 或日志。未消费的过期项在再次准备、主 App 刷新或过期配置启动时清理。进程使用中的临时凭据缓冲做尽力清零，不能据此宣称所有 Swift 运行时副本都已物理擦除。
3. 主 App 的停止按钮写入本会话的停止请求，扩展心跳读取后释放编码与 v3 会话并结束广播；系统录屏指示也可随时停止。App UI 只信任本扩展会话 ID 匹配且五秒内的状态心跳，不使用 `UIScreen.isCaptured` 推断正在共享。失联心跳显示失联，不继续显示活动共享。

双 target 需要同一已注册 App Group 和共享 Keychain access group，配置见 `ScreenBridge.entitlements`、`Broadcast/ScreenBridgeBroadcast.entitlements` 与 `project.yml`。现有 bundle ID 保持稳定。没有相应 Development 签名/描述文件时，共享容器或 Keychain 返回错误，准备及扩展启动会明确失败；无签名 Simulator build 不证明这些权限已可分发。

## 队列、数据及时间戳

原始视频只保留最新一个等待样本和最多一个编码中样本；帧率限制发生在编码前，不丢弃已经编码的 P 帧。像素池设置分配上限。VideoToolbox 输出经过严格 AVCC 长度校验后转为 Annex-B，并在关键帧附加 SPS/PPS。媒体像素和编码视频不写磁盘。v3 Rust adapter 仍独立执行 PAKE、认证加密、分片和 NACK，合成测试中的 fixture 不能替代这些协议测试。

ReplayKit 公开样本 PTS 契约没有提供可据以证明的 native host clock 起点。本实现仅用本地样本进入时刻安排编码顺序，传输头中的 `capture_us=0` 明确表示采集时间未知，接收统计必须排除该值。编码帧/发送接受帧只是本地观测，不是观看端实际显示、物理屏幕采集延迟或完整端到端延迟。

## 无设备验证

`bash tools/test-ios-broadcast.sh` 使用离屏合成像素、真实 VideoToolbox 和明确标注的 C host fixture，验证配置有效期、会话匹配/失联、prepared/active/terminal 状态解释、一次性凭据保留/清理决策、AVCC 边界、首帧 SPS/PPS/IDR、未知采集时间和停止释放。它不访问 ReplayKit、屏幕、Keychain、真机或签名，也不证明生产 v3 收流。

Simulator 编译可验证 Swift、Extension 链接和静态库导出；后续取得适用于 App、Extension、App Group 和 Keychain 的合法签名后，仍须验证系统开始/停止、应用前后台、锁屏、系统撤权、扩展异常退出和真实控制端收流。

2026-12-12 整合验证：Rust 1.100.1 的 device/simulator staticlib 与 xcframework、Xcode 26.2 的 arm64 Simulator App/Extension 构建、unsigned device archive/IPA（0.1.0/build100）通过；脚本针对性检查为28项。补齐了 Extension 与主 App 一致的 Simulator arm64 架构限制，避免请求 xcframework 未提供的 x86_64。以上不证明实际 provisioned App Group/Keychain 权限或真机广播已通过。

2026-12-14 状态桥接复验将无设备 fixture 增至51 checks，并重跑 `tools/build-ios.sh`：Rust stable device/simulator staticlib、xcframework 和 Xcode 26.2 Simulator App/Extension 构建通过。FFI 脚本现在显式选择 `cargo +stable`，避免在默认命令指向未安装 Apple targets 的 nightly 环境失败。终止、不可读状态文件、扩展心跳失联或配置过期后，App 清理对应 session 的未消费 Keychain 凭据；新 session 等待用户启动 ReplayKit 时仍保留凭据。没有调用 ReplayKit picker、读取/删除真实 Keychain 凭据、安装设备或请求录屏授权；扩展实际崩溃和系统撤权仍待签名真机验收。

## 暂停恢复竞态修复

后续修复了恢复提交前并发样本使wakeScheduled遗留、恢复后不再编码的竞态：入口先关闭，在串行视频队列完成当前revision的恢复后再开放；新暂停/停止使旧恢复失效，快速暂停再恢复仍释放旧host。42项合成检查使用阻塞队列确定性验证恢复前输入关闭、恢复后首样本编码、旧恢复不能覆盖新暂停、快速暂停恢复释放重建，以及stop后不再重开。独立复核与Simulator整合构建、unsigned device IPA重新打包通过；这仍不证明ReplayKit/Keychain真机生命周期。最新IPA SHA-256为f1b95e5144e23a0856d7703e9aa710fe336d6f29bb253186da7101da3b12792c。
