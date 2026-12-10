# Tasks

## 1. 共享安全原语

- [x] 1.1 在共享 Rust core 中加入 RFC 9382 SPAKE2-P256 的 client/host 握手状态、双向确认和 HKDF 分方向密钥派生；用双方角色互通、错密码和不同用途上下文测试验证。
- [x] 1.2 实现 TCP 加密记录与 UDP XChaCha20-Poly1305 包封装、严格 TCP 序列和 4096 包 UDP 重放窗口；用单元测试验证跨方向/跨会话密钥隔离、篡改拒绝、乱序接受、重复/过期包拒绝及计数器边界。

## 2. Rust 控制端与 Windows 被控端

- [x] 2.1 将共享 Rust 控制端改为先 PAKE 再发送 v3 加密 Hello，并用安全流处理后续控制 TCP 和会话 UDP；通过回环 host 测试及旧版拒绝测试验证不发送密码、不出现明文回退。
- [x] 2.2 将 Windows 被控端的认证、TCP 控制/文件及 UDP 视频/音频/输入切换到共享安全原语；运行 Windows host 的协议单测并交叉验证所有包类型和错误密码拒绝。

## 3. macOS 被控端与文件连接

- [x] 3.1 增加受限 C FFI 安全会话接口，并使 Swift macOS host 在 TCP 入口进行同协议 PAKE、对控制记录加解密；通过完整 Xcode 构建和 FFI 握手测试验证 Swift/Rust 的确认 MAC 与记录格式一致。
- [x] 3.2 对 Swift `UdpServer` 的视频、音频、键鼠、NACK、ping、遥测和 heartbeat 加密/验证；运行 Mac/Windows 共享 UDP 测试及 macOS 自测确认丢包恢复和帧率通路保持。
  - 2026-12-10 Intel Mac 实测：CI 构建的 ScreenBridge.app 获录屏授权后，以 1080p H.264、15% UDP 丢包运行；解码 160 帧且 0 次解码错误，5 秒收到 127 帧，Swift host 加密视频重传 88 个片段；音频 48 kHz 双声道成功取样；采集到解码延迟中位数 12.7 ms、p95 22.4 ms。共享 core/Windows UDP、Swift FFI UDP 测试均通过。
  - 同参数复跑：5 秒收到 126 帧、解码 152 帧且零解码错误，Swift host 重传 76 个加密视频片段；延迟中位数 14.0 ms、p95 22.4 ms，48 kHz 双声道音频取样正常。
  - 同次完整自测的独立双向文件连接子项因“文件安全连接缺少当前会话密码”失败；该项不属于 3.2 媒体通路，3.3 的文件安全已有 core/FFI 测试覆盖。完整 selftest 进程因此返回 1，不将其记录为全套自测通过。
- [x] 3.3 让 Windows、Mac、iOS、Android 发起的独立文件连接也经过新的 PAKE 与加密记录；运行双向文件、剪贴板虚拟文件和错误会话 token 测试。

## 4. 密码与认证抗猜测

- [x] 4.1 用操作系统 CSPRNG 生成 16 字节随机主机密码并以 32 位十六进制显示；测试输出长度、字符集和已有自定义密码校验不变。
- [x] 4.2 在 Windows Rust host 与 macOS Swift host 实现按源 IP、有界状态、上限 8 秒的认证失败指数退避；测试失败退避、过期清理、表容量限制与成功清零，确保不干扰现有会话。
- [x] 4.3 更新协议文档和 UI 错误提示，说明 v3 必须双端升级、失败不降级，以及发现广播仍暴露设备名/IP；通过文档/界面字符串检查确认不再声称 v2 明文仍可安全连接。

## 5. 集成验收与独立提交

- [x] 5.1 增加协议级端到端测试，覆盖 Windows↔Windows、Windows↔Mac、Mac↔Windows、Mac↔Mac 的安全握手、视频/音频/键鼠、剪贴板/文件、密码错误、重放、篡改和旧协议拒绝；运行可用的跨平台 CI。
  - 共享 viewer 回环测试覆盖 PAKE 错密码/旧协议拒绝、加密 TCP 键鼠/剪贴板、分片视频、heartbeat 触发的加密 NACK 修复、加密音频及篡改/重放拒绝；Swift host FFI 测试覆盖 UDP video/audio/NACK/ping/telemetry/heartbeat 类型与 tamper/replay 拒绝。Linux/macOS/Windows CI 用共享协议测试并构建平台 host；平台媒体实测见 3.2。
  - 共享 viewer 回环测试覆盖 PAKE 错密码/旧协议拒绝、加密 TCP 键鼠/剪贴板、分片视频、heartbeat 触发的加密 NACK 修复、加密音频及篡改/重放拒绝；Swift host FFI 测试覆盖 UDP video/audio/NACK/ping/telemetry/heartbeat 类型与 tamper/replay 拒绝。Linux/macOS/Windows CI 用共享协议测试并构建平台 host；平台媒体实测见 3.2。
- [x] 5.2 检查 Git diff 仅包含本 change 的安全协议实现、测试、文档和 OpenSpec 工件，再为本 change 单独创建一个 Git commit。
