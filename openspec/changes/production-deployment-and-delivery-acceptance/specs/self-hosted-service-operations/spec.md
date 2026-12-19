# Spec Delta

## Purpose

为 ScreenBridge 自托管信令与 TURN 部署提供可检查的上线、运行、恢复和凭据轮换行为。运维状态 SHALL 如实区分进程健康、服务可达和真实 ICE/TURN 会话成功。

## ADDED Requirements

### Requirement: Production deployment validates operator configuration before exposure
自托管信令与 TURN 部署 SHALL 在对公网开放前验证必需的域名、证书、TURN 外部地址、共享密钥和防火墙/中继端口配置；验证失败时 SHALL 给出具体配置项并保持未就绪状态。

#### Scenario: Required production configuration is absent or inconsistent
- **WHEN** 运维检查发现域名、TLS/TURN 证书、外部 IP、共享密钥或监听/relay 端口缺失或彼此不匹配
- **THEN** 部署检查 SHALL 标记未就绪、指出失败项，并且 SHALL NOT 把健康响应解释成公网远控可用

#### Scenario: Production configuration passes local preflight
- **WHEN** 所有必需配置格式、证书有效期和端口声明检查通过
- **THEN** 运维工具 SHALL 报告配置预检通过，同时说明仍须从外部网络完成信令及 ICE/TURN 会话验收

### Requirement: Service health and end-to-end connectivity are reported separately
自托管部署 SHALL 分别报告信令进程健康、WSS/DNS/TLS 可达性、TURN 分配能力和端到端 ScreenBridge 会话结果；单项成功 SHALL NOT 被提升为未测试层级的成功。

#### Scenario: Health endpoint responds but external session has not been tested
- **WHEN** 本机或反向代理 health check 成功，而外部控制端尚未完成配对和会话握手
- **THEN** 运维状态 SHALL 仅报告对应 health/WSS 检查结果，并将端到端连接标记为未验证

#### Scenario: Direct ICE and TURN relay are independently tested
- **WHEN** 操作员从目标外部网络分别运行强制直连和 relay-only 会话测试
- **THEN** 验收结果 SHALL 记录实际选中的网络路径、失败阶段和测试拓扑，且 SHALL 确认 relay 服务未读取 ScreenBridge 会话载荷

### Requirement: Restart and recovery preserve the ephemeral signaling boundary
信令服务重启后 SHALL 使重启前的一次性邀请失效，不得恢复或重放房间协商数据；健康恢复后 SHALL 允许创建新邀请和新会话。

#### Scenario: Signaling service restarts during an outstanding invite
- **WHEN** 运维重启信令服务且内存中的邀请码或协商队列尚未过期
- **THEN** 旧邀请码 SHALL 被拒绝，客户端 SHALL 获得可理解的重新发起邀请说明，且服务 SHALL NOT 从持久存储恢复 SDP、candidate 或会话载荷

#### Scenario: Service returns after restart
- **WHEN** 信令与 TURN 进程恢复健康并通过各自 readiness check
- **THEN** 新邀请和短时 TURN 凭证 SHALL 能创建，旧连接 SHALL NOT 被报告为已恢复，且新 ICE 会话须重新完成 PAKE

### Requirement: TURN credentials and deployment secrets support controlled rotation
部署 SHALL 将 TURN 共享密钥、私钥和环境配置与仓库及常规日志隔离；密钥轮换 SHALL 有限期完成切换并验证旧短时凭证过期、新凭证可用。

#### Scenario: Operator rotates the TURN shared secret
- **WHEN** 操作员按部署流程同步更新 coturn 与信令服务的共享密钥并重启服务
- **THEN** 轮换验收 SHALL 验证新凭证可建立 relay 分配、旧凭证在限定有效期后失效，且密钥值未出现在输出或版本控制中
