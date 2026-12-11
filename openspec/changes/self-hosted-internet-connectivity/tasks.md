# Tasks

## 1. ICE DataChannel 传输原型

- [x] 1.1 新增 Rust WebRTC ICE 传输模块，使用可靠控制 DataChannel 和无序/不重传媒体 DataChannel；运行本机双端测试，验证 SDP/candidate 交换和数据传输不依赖公网服务。
- [x] 1.2 将现有 v3 PAKE 控制流和认证 UDP 包接入 DataChannel adapter；测试回环主机/控制端会话、错误密码拒绝和丢包恢复，并确认原局域网 socket 路径保持可用。
  - 自托管信令直连与 TURN-only 测试均完成 v3 SPAKE2、加密控制记录和方向隔离 UDP AEAD；错误密码被双方拒绝。DataChannel 测试覆盖 NACK 与重发片段传输，原有 `screenbridge-core` NACK/heartbeat/丢包修复测试通过；本任务新增代码只接入新 adapter，未修改旧 LAN socket 实现。
  - 本机自托管信令/ICE 测试在 DataChannel 内运行现有 v3 SPAKE2 控制用途握手、控制记录加解密、UDP AEAD packet、NACK 与重传片段；错误密码双方均拒绝。`screenbridge-core` 原 LAN NACK/丢包测试仍通过，LAN 网络代码未改动。

## 2. 自托管信令与 TURN

- [x] 2.1 实现 WSS rendezvous 服务，用高熵、单次使用且过期的邀请码配对；只转发 SDP/ICE 协商与短期 TURN 凭证，并测试配对、过期、重用拒绝和房间数量限制。
- [x] 2.2 提供可自托管 TURN 部署和短期凭证；关闭直连候选运行双端测试，验证 ICE 回退到 TURN 且中继载荷仍为 DTLS 加密 DataChannel 数据。

## 3. 跨端集成与路径选择

- [x] 3.1 将 Rust 传输接入 Windows/macOS 桌面端与 iOS/Android 控制端；macOS Swift 媒体主机通过本机 socket adapter 保持兼容，并在各平台验证会话启动、结束和重连。
  - 桌面 Rust viewer、macOS Swift/FFI viewer、iOS/Android mobile FFI 共享同一个 `screenbridge_net_connect` / loopback proxy 接口；桌面 host CLI 也可用 `--signal-url` + `--invite` 启动自有公网被控桥接。LAN socket 路径保持默认，公网隧道销毁时会关闭代理任务。Rust 97 项 core、mobile FFI 3 项、internet transport 7 项测试通过，Swift 源码解析通过。
- [x] 3.2 加入彼此独立的网络路径选项：自动、优先直连、优先中继、仅局域网；实时状态显示实际 ICE/TURN 路径，并验证协议兼容模式不会被网络选项隐式切换。
  - `NetworkPathPolicy` 与自有远控/RDP/Apple Screen Sharing 协议选择分离；CLI、移动端设置和 Apple viewer 均支持四种策略。ICE 选择结果以“互联网直连”或“自有中继”写入会话状态，LAN-only 不访问信令/STUN/TURN；core wire-format 测试、Apple/iOS Swift parse 和 ICE direct/relay 测试通过。

## 4. 端到端验收

- [x] 4.1 运行 Windows、macOS、iOS、Android 与自托管服务 CI/集成测试；验证局域网 v3、ICE 直连、TURN 回退、邀请码过期、错误密码拒绝以及不会降级到明文协议。
  - 本地：core 97 项、mobile FFI 3 项、internet transport 7 项、signaling 9 项测试通过；覆盖 PAKE/记录安全、错误密码、邀请码过期/重用、ICE 直连、TURN-only 回退、DataChannel 控制/媒体、v3 viewer 代理 ping/pong 与 LAN 路径保留；OpenSpec strict 和 Swift parse 通过。
  - GitHub Actions：桌面 workflow run [48692503061](https://github.com/kingsword09/screen-bridge/actions/runs/48692503061) 的 macOS、Intel macOS self-test app、Windows 全部通过；iOS workflow run [48692508114](https://github.com/kingsword09/screen-bridge/actions/runs/48692508114) 通过；Android workflow run [48689699115](https://github.com/kingsword09/screen-bridge/actions/runs/48689699115) 通过。CI runner 的屏幕录制限制仍只影响真实采集自测，不影响构建与协议集成测试。
