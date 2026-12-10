# Proposal

## Why

ScreenBridge 目前只能通过手动 IP 或局域网发现建立直连；两端位于不同 NAT 或防火墙后时，用户无法可靠地找到对方，也没有中继路径。现有 v3 会话已提供 PAKE 认证和端到端加密，现在需要补齐自有信令、标准 ICE 直连和自托管 TURN 回退，才能按既定目标连接公网设备。

## What Changes

- 增加可自托管的 WebSocket 信令服务，以短时一次性邀请码配对并交换 WebRTC SDP/ICE candidates；服务不保存账号、会话内容或长期设备目录。
- 使用标准 WebRTC ICE 优先建立端到端 UDP DataChannel；直连不可用时，经 ScreenBridge 运维方配置的 TURN 服务中继 DTLS 加密数据。
- 将现有 v3 PAKE/TCP 控制记录封装在可靠有序 DataChannel，将现有 UDP 媒体/输入包封装在不可靠 DataChannel；局域网 IP 直连继续作为低延迟路径。
- 提供自动、优先直连、优先中继和仅局域网网络路径策略；协议兼容选择（自有远控、Windows RDP、macOS 屏幕共享）继续分开设计。
- UI 展示当前真实选中的网络路径、配对/ICE 状态和失败原因；不把候选地址交换误报为已连接。
- 增加服务部署配置与路径测试，覆盖直接 ICE、TURN 回退、错误邀请码、过期会话和中继上的加密载荷。

## Capabilities

### New Capabilities

- `internet-connectivity`: 使用自有短时信令配对、标准 ICE 直连和自托管 TURN 中继建立跨公网的安全远控会话。

### Modified Capabilities

无。当前仓库没有归档到 `openspec/specs/` 的 `connection-status` 主规格；路径状态由新能力定义，本 change 不改动 `session-security` 的 PAKE/记录要求。

## Impact

- Rust workspace：信令客户端、WebRTC DataChannel/ICE transport adapter、服务端 rendezvous 进程与配置。
- 服务部署：ScreenBridge signaling 服务、TURN 服务器（自托管 coturn）及反向代理/TLS 设置。
- Windows/macOS host 与 viewer、iOS/Android Rust FFI viewer 的新网络路径和路径状态。
- UI：邀请码、服务地址、自动/优先直连/优先中继/仅局域网策略及真实路径标签。
- 验证：本机双端 ICE、容器化信令/TURN、候选过期/错误码以及 Windows/macOS/iOS/Android 构建；公网 NAT 实测需部署实际信令和 TURN 服务。
