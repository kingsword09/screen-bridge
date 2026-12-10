# Spec Delta

## Purpose

让 ScreenBridge 两端在不同 NAT/防火墙之后通过自有信令交换短时连接信息，优先使用标准 ICE 直连，并在需要时经自托管 TURN 加密中继建立会话。

## ADDED Requirements

### Requirement: 信令服务只做短时配对和连接协商
ScreenBridge SHALL 使用用户配置的自有信令服务为两端建立限时配对，并交换 WebRTC 会话描述、ICE candidates 与短时 TURN 凭证；信令服务 SHALL NOT 转发、解密或持久保存远控会话内容。

#### Scenario: 主机创建一次性邀请
- **WHEN** 被控端请求生成公网连接邀请
- **THEN** ScreenBridge SHALL 创建不可预测、限时且最多配对两端的一次性邀请码，并显示过期状态

#### Scenario: 控制端加入邀请
- **WHEN** 控制端提交有效邀请码
- **THEN** 信令服务 SHALL 将其与唯一主机配对并只转发必要的协商消息，不得保存长期设备目录或远控载荷

#### Scenario: 邀请无效或已过期
- **WHEN** 控制端提交错误、已使用或过期的邀请码
- **THEN** 信令服务 SHALL 拒绝配对并返回可理解错误，且不得暴露会话密钥或连接密码

### Requirement: ICE 直连优先且可回退自有中继
ScreenBridge SHALL 使用标准 ICE 检查可用直连路径；自动或优先直连策略在直连失败时 SHALL 按策略连接用户配置的 TURN 服务。

#### Scenario: 两端可直接互通
- **WHEN** ICE 检查发现一条可用的端到端 UDP 路径
- **THEN** ScreenBridge SHALL 在 ICE 直连上建立远控数据通道，并将当前路径报告为“互联网直连”

#### Scenario: 直连失败并允许中继
- **WHEN** 所选策略允许中继且 ICE 直连候选均失败
- **THEN** ScreenBridge SHALL 经用户配置的 TURN 服务建立连接，并将当前路径报告为“自有中继”

#### Scenario: 仅局域网策略
- **WHEN** 用户选择“仅局域网”
- **THEN** ScreenBridge SHALL 只尝试现有局域网/IP 直连，不连接信令、STUN 或 TURN 服务

#### Scenario: 优先中继策略
- **WHEN** 用户选择“优先中继”
- **THEN** ScreenBridge SHALL 使用配置的 TURN 中继路径并避免向对端发送可用于直连的公网候选地址

### Requirement: 中继不降低会话端到端安全性
ScreenBridge SHALL 在 WebRTC DataChannel 内继续执行现有 v3 PAKE 会话认证和加密记录；TURN 中继 SHALL 只转发 DTLS 加密的数据报，不持有会话密码或会话密钥。

#### Scenario: 经 TURN 中继建立会话
- **WHEN** 用户的数据通过 TURN 服务转发
- **THEN** 只有完成原有 v3 PAKE 的两端 SHALL 能解密控制、屏幕、音频、剪贴板和文件内容

#### Scenario: 经信令服务交换候选信息
- **WHEN** 信令服务器转发 SDP、ICE candidates 或短时 TURN 凭证
- **THEN** 服务端 SHALL 无法据此读取远控载荷、会话密码或 v3 会话密钥

### Requirement: 网络路径策略与远控协议选择相互独立
ScreenBridge SHALL 将自动/优先直连/优先中继/仅局域网网络路径策略与自有远控、Windows RDP、macOS 屏幕共享等协议选择分别呈现和保存。

#### Scenario: 用户选择网络路径策略
- **WHEN** 用户设置自动、优先直连、优先中继或仅局域网
- **THEN** 该选择 SHALL 只改变所选远控协议使用的网络路径，不得隐式切换到另一种远控协议

#### Scenario: 查看当前连接状态
- **WHEN** ICE 协商或会话建立进行中
- **THEN** ScreenBridge SHALL 区分“正在协商”、“互联网直连”、“自有中继”、失败和已连接，并且只有会话握手成功后才显示“已连接”
