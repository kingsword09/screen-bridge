# ScreenBridge

ScreenBridge 的目标是让 Windows、macOS、手机和平板互相连接控制。当前仓库以 MIT 许可的 uulan 为功能起点，已经包含 Windows/macOS 桌面端和 iOS/Android 控制端；Android 被控能力在独立 Agent flavor 中评估，不进入原有 controller 包。上游来源与当前限制见 [UPSTREAM.md](UPSTREAM.md)。

## 当前能力

- Windows 和 macOS 桌面程序都可以作为控制端或被控端，代码覆盖 Windows↔Windows、Windows↔macOS、macOS↔Windows、macOS↔macOS 四种组合。上游项目主要验证了跨系统组合，同系统组合的实机验证较少。
- iOS/iPadOS 和 Android controller 可连接桌面主机。Android Agent 已在 BKL-AL20 上验证 H.264 视频到 Mac 的真实 LAN 收流及显示层提交；API35 模拟器覆盖后台、旋转和系统撤权。物理显示延迟、持续热状态与功耗仍未验收，远程输入、音频及文件传输不可用。iOS ReplayKit 的最小 H.264 host adapter 已实现并通过构建，真实广播仍待签名设备验证；不提供通用远程输入。详见 [移动设备证据](docs/handoff-device-validation.md)。
- iOS/iPadOS 和 Android 控制端可在兼容 Mac 会话的「快速操作」中开启实验性「Mac 多指手势」。支持远端捏合、旋转、三指拖移和三指或四指窗口操作。默认关闭。应用响应和真机手感待验收，详见[手势表、开源调研与测试记录](docs/mobile-mac-trackpad.md)。
- 桌面会话包括实时屏幕、键鼠输入、音频、剪贴板、多显示器和文件传输。
- 视频支持 H.264 和硬件兼容时的 HEVC（H.265）；macOS host 在首次 HEVC 编码会话创建失败或 5 秒内无压缩帧输出时会在握手前回退到 H.264。4K/高帧率的设备覆盖验收仍未完成；AV1 和 ProRes 尚未接入实时远控。
- 网络支持局域网直连，以及用户自托管的 WSS 信令、ICE 互联网直连和 TURN 中继；公网部署、真实网络矩阵和运营配置仍需最终验收。项目不提供账号托管服务。

## 安全状态

局域网会话使用 v3 协议：连接密码经 SPAKE2-P256 认证，不在网络上发送；控制 TCP、文件连接和会话 UDP 使用方向隔离的认证加密与重放保护。两端都必须运行支持 v3 的 ScreenBridge，握手失败时不会回退到 v2 明文协议。局域网发现仍会广播设备名，并让连接方看到设备 IP。

公网路径使用自托管信令与 ICE/TURN 建立连接，屏幕控制仍在 v3 PAKE 会话内端到端加密，中继只转发加密载荷。生产服务配置、故障恢复和独立安全审计仍未完成。

## 平台和构建

桌面端目标为 macOS 13+ 和 Windows 10/11 x64；Mac 被控端需要屏幕录制及辅助功能权限。Windows 锁屏、登录界面和 UAC 控制需要安装系统服务并授权。移动端目标为 Android 8+ 和 iOS/iPadOS 16+，其系统版本、签名和分发要求以对应平台工具链为准。

开发需要 Rust stable。macOS 还需要 Xcode/Swift 工具链；移动端需要相应的 Xcode 或 Android SDK/NDK。仓库里的 `tools/` 和 `mobile/` 目录包含各平台构建脚本。

```sh
cargo test -p screenbridge-core
```

Mac 主机可用 `tools/selftest-mac.sh` 检查本机采集、编码、解码和输入通路；Windows 与移动端构建需要对应平台环境。

## 开发方式

项目按 OpenSpec change 推进：每项功能先写 proposal、spec、design 和 tasks，再逐项实现、验证，并为每个完成的 change 单独创建 Git commit。规格位于 `openspec/`，上游来源与许可证记录在 [UPSTREAM.md](UPSTREAM.md)。

Windows RDP 与 Apple Screen Sharing 的服务端准备、安全模式和当前支持矩阵见[桌面兼容协议连接指南](docs/compatibility-connection-guide.md)。RDP 内嵌连接和 Apple 内嵌 RFB 仍关闭；macOS 上可由用户单独请求系统 Screen Sharing app 处理目标，但 ScreenBridge 不观察其认证、安全类型、加密、画面或断开状态，也不把该交接当作安全验收。

## 完整路线图

全部立项目标、任务状态和验收缺项见 [完整任务总表](docs/project-status.md) 与 [设备验收交接](docs/handoff-device-validation.md)。

1. **跨平台基础与网络**：桌面双向互控、手机控制桌面、统一产品身份、连接状态、安全局域网和自建公网 ICE/TURN 已实现并通过对应 CI/协议测试。
2. **移动被控端**：Android MediaProjection/v3 视频原型已通过部分真机和模拟器验证，iOS ReplayKit 视频适配已实现；继续补齐完整媒体测量、iOS 真机广播生命周期、持续热状态与功耗。未支持的触控、键盘、音频和文件功能必须继续明确标示。
3. **兼容协议**：共享协议/目标/capability 模型和桌面选择入口已实现，且保持与 ScreenBridge 网络路径分离；RDP 内嵌 connector 与 Apple 内嵌 RFB 仍需真实 endpoint 安全和互通验收，未通过前保持关闭。macOS 用户可明确把无凭据目标交给系统 Screen Sharing app，系统托管状态不会标成 ScreenBridge 已连接或已验证安全。服务端准备、认证数据流、安全模式和当前支持矩阵见 [兼容协议连接指南](docs/compatibility-connection-guide.md)。
4. **媒体质量**：HEVC 编码失败或不产帧时回退 H.264 的逻辑已实现。已有 HUAWEI BKL-AL20→Mac 的真实 LAN 视频收流和显示层提交记录，但它是 800×1600@30 目标的移动 Agent 样本，不代表桌面 4K 或高刷新验收；当前合格的跨设备 4K@60 与 1440p/1080p 高刷结果仍为空。AV1 尚无目标设备同条件性能对照，不加入运行时；ProRes 当前不采用为通用实时远控。具体设备表现、缺测项和平台限制见 [2026-12-13 媒体质量快照](openspec/changes/media-quality-validation/evidence/media-roadmap-2026-12-13.md) 与媒体质量 change 的决策记录。loopback、离屏 codec、模拟器、fixture 和 CI 均不替代目标设备结果。
5. **交付验收**：跨平台安装包身份/升级、真实设备媒体质量矩阵、自托管公网服务部署和恢复验收仍在 OpenSpec 路线图中；当前已完成生产配置 preflight、本机 Compose 健康/WSS/STUN探测与重启恢复、发布产物清单及源码身份检查；本地结果仍不能替代真实公网 ICE/TURN、签名包和升级验收。上述子项完成前，整体产品目标仍在进行中。
