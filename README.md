# ScreenBridge

ScreenBridge 的目标是让 Windows、macOS、手机和平板互相连接控制。当前仓库以 MIT 许可的 uulan 为功能起点，已经包含 Windows/macOS 桌面端和 iOS/Android 控制端代码。上游来源与当前限制见 [UPSTREAM.md](UPSTREAM.md)。

## 当前能力

- Windows 和 macOS 桌面程序都可以作为控制端或被控端，代码覆盖 Windows↔Windows、Windows↔macOS、macOS↔Windows、macOS↔macOS 四种组合。上游项目主要验证了跨系统组合，同系统组合的实机验证较少。
- iOS/iPadOS 和 Android 目前是控制端，可连接桌面主机；手机作为被控端还没有实现。
- 桌面会话包括实时屏幕、键鼠输入、音频、剪贴板、多显示器和文件传输。
- 视频支持 H.264 和硬件兼容时的 HEVC（H.265）；AV1 和 ProRes 尚未接入实时远控。
- 当前连接方式是局域网设备发现与直接连接。没有账号服务、互联网打洞、公网信令或中继。

## 安全状态

局域网会话使用 v3 协议：连接密码经 SPAKE2-P256 认证，不在网络上发送；控制 TCP、文件连接和会话 UDP 使用方向隔离的认证加密与重放保护。两端都必须运行支持 v3 的 ScreenBridge，握手失败时不会回退到 v2 明文协议。局域网发现仍会广播设备名，并让连接方看到设备 IP。

本 change 尚未实现公网信令、NAT 穿透或中继；它只保护现有局域网直连。协议尚未经过独立安全审计。

## 平台和构建

桌面端目标为 macOS 13+ 和 Windows 10/11 x64；Mac 被控端需要屏幕录制及辅助功能权限。Windows 锁屏、登录界面和 UAC 控制需要安装系统服务并授权。移动端目标为 Android 8+ 和 iOS/iPadOS 16+，其系统版本、签名和分发要求以对应平台工具链为准。

开发需要 Rust stable。macOS 还需要 Xcode/Swift 工具链；移动端需要相应的 Xcode 或 Android SDK/NDK。仓库里的 `tools/` 和 `mobile/` 目录包含各平台构建脚本。

Cloudflare TURN 凭据服务与部署方式见 [Cloudflare TURN connectivity](docs/connectivity/cloudflare-turn.md)。

```sh
cargo test -p uulan-core
```

这是继承上游的内部 crate 名称，后续可在独立 OpenSpec change 中重命名。Mac 主机可用 `tools/selftest-mac.sh` 检查本机采集、编码、解码和输入通路；Windows 与移动端构建需要对应平台环境。

## 开发方式

项目按 OpenSpec change 推进：每项功能先写 proposal、spec、design 和 tasks，再逐项实现、验证，并为每个完成的 change 单独创建 Git commit。规格位于 `openspec/`，上游来源与许可证记录在 [UPSTREAM.md](UPSTREAM.md)。

近期优先顺序：安全局域网传输、连接模式与状态显示、自有公网信令/直连/中继、Android 被控端评估，然后再扩展 RDP/Apple 屏幕共享兼容和更多实时 codec。
