# ScreenBridge 跨设备验收交接

本 handoff 延续 Codex 会话 [`01a264ae-24cb-7832-bff2-86cdab201cc5`](codex://threads/01a264ae-24cb-7832-bff2-86cdab201cc5) 的整体目标：交付安全的自托管跨平台远控，并按平台实际能力支持移动设备被控评估、Windows RDP 和 Apple Screen Sharing；协议选择必须独立于网络路径，不能因连接失败降级到其他协议或把兼容协议伪装成 ScreenBridge ICE/TURN。

完整验收标准仍以两个活跃 OpenSpec change 为准：[`mobile-controlled-host-assessment`](../openspec/changes/mobile-controlled-host-assessment/tasks.md) 与 [`compatibility-protocol-connectors`](../openspec/changes/compatibility-protocol-connectors/tasks.md)。本文件集中记录接手环境、证据和设备相关阻塞，不替代 change 中的任务清单。

## 接手位置

- 仓库：`kingsword09/screen-bridge`
- 分支：`codex/self-hosted-connectivity`
- 本次交接基线：`bbc0378`（应从远端分支获取最新提交）
- 原开发 worktree：`/private/tmp/screenbridge-connectivity`；其他电脑请从远端重新检出，不依赖此临时路径。
- Android CI：run [48813831337](https://github.com/kingsword09/screen-bridge/actions/runs/48813831337) 通过；包含 Rust Android FFI 构建、controller/agent 单测、两个 Debug APK 构建，以及合并 manifest 的 MediaProjection 权限隔离检查。

## 整体进度

| OpenSpec change | 状态 | 已完成 | 尚余 |
|---|---:|---:|---|
| bootstrap-screenbridge-foundation | complete | 8/8 | 0 |
| self-hosted-internet-connectivity | complete | 7/7 | 0 |
| connection-mode-status | complete | 7/7 | 0 |
| screenbridge-internal-rebrand | complete | 7/7 | 0 |
| mobile-controlled-host-assessment | in progress | 4/9 | 5 |
| compatibility-protocol-connectors | in progress | 1/15 | 14 |

此前完成的安全会话、局域网连接、自托管信令/ICE/TURN、状态显示和品牌 change 不需要重做。后续仍需处理移动被控真实设备验收、RDP/Apple connector 集成、路径能力和最终跨端回归。

## 已有验证与限制

- Android Agent 已有 MediaProjection → MediaCodec H.264 → v3 view-only host 原型。OpenSpec 2.3 已完成：触控/键盘分别报告 unsupported；拒绝授权、系统撤权、用户显式停止的状态决策有单测和权限说明。Android Actions 通过。
- Android 真机/模拟器仍未验收：需要实际检查授权拒绝/撤销、通知停止、应用后台、旋转和资源释放；也未测 CPU、内存、电量、首帧和端到端延迟。CI build 不能代替这些证据，且音频采集尚未实现。
- iOS ReplayKit Broadcast Upload Extension、系统 picker 和 `UIScreen.isCaptured` 探针已存在；iOS 远程输入明确 unsupported。仍需真机验证广播开始/停止/扩展异常退出，并完成样本到 host adapter 的传递和性能/分发评估。
- IronRDP low-level PoC 已通过 5 项安全/input 集成测试和 1 项凭据移交测试；`screenbridge-core` 99 项测试通过。Windows/macOS target 的 license graph 各 321 个包通过。缺真实 Windows Pro/Server endpoint 的 CredSSP/NLA、TLS/证书、首帧、输入、错误凭据和断线验收。
- 受控 Mac `192.168.1.102:5900` 通告 RFB `003.889` 安全类型 `30/33/35/36`，没有 VNCAuth type 2。用户已用 macOS 原生 Screen Sharing 成功连接；当前会话协商类型及认证后 framebuffer/input 是否加密仍未确认。控制端当前无 packet-capture 权限。
- 当前开发机缺 Android SDK/ADB 和完整 Xcode；GitHub Actions 能验证构建、单测和 manifest，不能代替设备授权、ReplayKit 生命周期或功耗测试。远程 Windows 主机不在当前局域网，接手环境需有 VPN/路由或其他直接可达路径。

## 需要可用的设备与网络

1. **Windows RDP：** Windows Pro、Enterprise 或可提供 RDP host 的 Windows Server；启用 Remote Desktop 与 NLA/CredSSP，测试账户有登录权限，服务端证书可验证或能由用户在本机确认 endpoint-scoped pin。接手电脑必须能直接路由到 endpoint（可经获准 VPN）；Windows Home 不能作为入站 RDP host。不要把用户名、密码或证书私钥写入 issue、日志、仓库或聊天。
2. **macOS Screen Sharing：** 一台受控 Mac，开启系统 Screen Sharing/Remote Management，并允许使用测试账号。需要确认实际协商的 Apple 安全类型，并在不记录凭据或真实桌面内容的条件下验证认证后的 framebuffer/input 是否加密。若证据拿不到，维持当前选择：只启动系统 `vnc://` viewer 并标记系统托管/ScreenBridge 未验证安全模式；嵌入式 RFB 保持关闭，不能启用 type 30 明文会话。
3. **Android：** Android 10+ 真机（优先记录厂商/型号/OS）和可安装 Agent APK 的权限。逐项测试录屏拒绝/撤销、通知停止、切后台、旋转和重新开始；记录尺寸、帧率、首帧/端到端延迟、CPU、内存、电量及会话时长。
4. **iOS/iPadOS：** iOS/iPadOS 16+ 设备、Xcode 16+ 和可签名安装的 App + Broadcast Extension。逐项测试系统 picker 开始/停止、系统停止、扩展异常退出、主 App 前后台转换；只有拿到样本和 adapter 实测结果后才更新能力声明。

## 建议执行顺序

1. 先补齐设备/路由信息，在两个 OpenSpec change 的原任务项下记录型号、OS/edition、授权方式和测试结果。真实 endpoint 任务不要用单元测试、CI 构建或 TCP 端口可达性替代。
2. 完成 Android 2.1/2.2 真机生命周期与媒体测量；完成 iOS 3.1/3.2 ReplayKit 生命周期和样本 adapter 实测。音频若无法纳入当前原型，应在 OpenSpec 中更新范围和验收，不要把未实现能力标为完成。
3. 完成 compatibility 1.1/1.2 的 Windows/macOS 安全、认证和画面/input 验收。Apple 只有全会话加密得到证据后才能考虑内嵌 connector；否则仅保留系统 viewer 路径。
4. 继续 compatibility 2.1–2.3 共享协议/target/capability 和桌面选择 UI；RDP/Apple connector 只能在真实 host 验收后启用。兼容协议无目标端 gateway 时，ICE/TURN 必须显示 unsupported。
5. 完成兼容协议各 connector、凭据隔离、错误说明和路径边界任务；最后执行 Windows/macOS/iOS/Android CI、LAN v3/ICE direct/TURN relay 回归、OpenSpec strict 和 `git diff --check`。

开始工作前先 `git pull --ff-only origin codex/self-hosted-connectivity`，再运行 `openspec list --json` 与对应 `openspec instructions apply --change <name> --json`。测试账号密码只在目标机系统提示或本地安全凭据流程中使用；不要复制到 Codex 会话。
