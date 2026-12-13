# ScreenBridge

ScreenBridge 的目标是让 Windows、macOS、手机和平板互相连接控制。当前仓库以 MIT 许可的 uulan 为功能起点，已经包含 Windows/macOS 桌面端和 iOS/Android 控制端；Android 被控能力在独立 Agent flavor 中评估，不进入原有 controller 包。上游来源与当前限制见 [UPSTREAM.md](UPSTREAM.md)。

## 当前能力

- Windows 和 macOS 桌面程序都可以作为控制端或被控端，代码覆盖 Windows↔Windows、Windows↔macOS、macOS↔Windows、macOS↔macOS 四种组合。上游项目主要验证了跨系统组合，同系统组合的实机验证较少。
- iOS/iPadOS 和 Android controller 可连接桌面主机。Android Agent flavor 已有 MediaProjection → MediaCodec → v3 的仅观看 host 原型；真机采集、生命周期和性能尚未验收，远程输入、音频及文件传输仍不可用（详见 [Android Agent 权限与生命周期](mobile/android/AGENT-PERMISSIONS.md)）。iOS ReplayKit 仍是屏幕广播原型，不提供通用远程输入。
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

Windows RDP 与 Apple Screen Sharing 的服务端准备、安全模式和当前支持矩阵见[桌面兼容协议连接指南](docs/compatibility-connection-guide.md)；真实 endpoint 未通过验收前，相关产品入口保持关闭。

## 完整路线图

1. **跨平台基础与网络**：桌面双向互控、手机控制桌面、统一产品身份、连接状态、安全局域网和自建公网 ICE/TURN 已实现并通过对应 CI/协议测试。
2. **移动被控端**：当前推进 Android MediaProjection/v3 仅观看原型、输入能力边界和 iOS ReplayKit 生命周期；还需 Android/iOS 真机验证、后台/撤权检查、媒体适配与功耗测量。未支持的触控、键盘、音频和文件功能必须继续明确标示。
3. **兼容协议**：分别规划 Windows RDP 与 macOS Apple Screen Sharing 的独立连接方式，与 ScreenBridge 自有协议及网络路径设置分开。
4. **媒体质量**：验证 4K 和高帧率的真实设备表现，修复 HEVC 编码器“创建成功但不产帧”时的能力探测与 H.264 回退，再评估 AV1 的协商、硬件覆盖和性能要求。
5. **交付验收**：完成跨平台安装包、真实设备媒体质量矩阵、自托管公网服务部署和恢复验收。上述子项完成前，整体产品目标仍在进行中。
