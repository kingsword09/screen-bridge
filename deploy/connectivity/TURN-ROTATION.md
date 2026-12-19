# TURN 共享密钥轮换与回滚

signaling 签发的 TURN REST 凭据以到期时间加每次签发新生成的随机 opaque id 作为用户名，再以共享密钥计算 HMAC-SHA1 并 Base64 编码密码；coturn 使用相同密钥验证。Host 和 viewer 每次 PeerReady 可分别获得不同的 username/credential。当前生产信令的凭据有效期为 600 秒。共享密钥、短期用户名/密码、邀请码和完整 .env 均不得进入 Git、聊天、shell history、普通日志或 CI artifact。

## 测试/预生产部署的操作步骤

1. 确认维护窗口和部署版本。通过操作员已有秘密管理工具生成并保管新密钥，同时保留可回滚的旧密钥；不要在终端内联赋值、命令参数或聊天中粘贴秘密。备份文件只进入受控私密渠道。
2. 轮换前，取得真实 signaling 新签发的短期凭据，并在受控 coturn 上建立新 allocation。分别记录“凭据签发”“allocation”和真实 TURN-only/PAKE 会话结果，不记录实际用户名、密码、nonce、候选地址或屏幕内容。
3. 用同一维护事务更新 signaling 与 coturn 的 TURN_SHARED_SECRET。确认服务启动配置引用同一新版本后重启两个服务。仅修改 .env 不会改变已经运行的容器环境或 command；对于本仓库 Compose，应使用重建而非只执行 restart：

       docker compose --env-file .env -f compose.yml up -d --no-deps --force-recreate signaling coturn

   不要输出完整的 docker compose config、容器 inspect 环境或 coturn 启动参数，因为当前模板把共享密钥插入 coturn 参数。正式环境应按操作员的秘密管理流程限制容器管理权限，并审阅日志/进程可见性。
4. 从真实 signaling 取得新凭据并验证新 allocation，再建立新的 TURN-only、ScreenBridge PAKE 会话。重启导致的旧 allocation/会话中断应被视为预期中断，不声称恢复旧会话。
5. 用轮换前的旧凭据建立**新的** allocation，验证旧凭据不再可用。移除旧密钥并重建 coturn 后，旧凭据可能在原定到期前立即失效；要求是最多在期限后失效，不承诺轮换期间继续可用。已有 allocation 的生命周期与新 allocation 的凭据校验是不同事项，应单独记录。
6. 另在不更改密钥的测试环境中验证真实默认 600 秒凭据到期后的新 allocation 被拒绝，并记录签发时刻、客户端/服务端时钟和实测时长。短 TTL fixture 不能替代这项默认期限和真实信令流程验证。

## 半同步失败与回滚

若 signaling 已更新而 coturn 未更新（或相反），新签发凭据应不能建立 allocation。不要降低 TURN 认证要求、延长过期凭据、保留无限期双密钥或改为无认证中继来掩盖失败。

通过同一私密工具把两服务同步回滚到上一密钥版本，重建 signaling 与 coturn。确认从回滚后 signaling 新取得的凭据能建立新 allocation，错误密钥签发的凭据被拒绝，再验证新 TURN-only/PAKE 会话。若回滚服务健康但 allocation 仍失败，继续检查密钥版本一致性、时钟、短期凭据到期、服务重建结果和网络策略；健康响应或 STUN Binding 不是认证 allocation 的证据。

## 可丢弃本地实验

    python3 deploy/connectivity/turn_rotation.py
    python3 -m unittest discover -s deploy/connectivity -p 'test_turn_rotation.py' -v

工具只接受本地 Unix-socket Docker context，要求已有 coturn/coturn:4.6.3 和 python:3.12-slim-bookworm 镜像，不执行 pull。它创建随机唯一的 internal Docker network 和两个临时容器，不发布 host 端口、不访问操作员 .env、不启用 loopback peer，也不发送 permission、ChannelBind 或媒体 payload。新旧密钥仅写入权限 0600 的临时配置；临时目录为 0700，容器使用与宿主文件相同的非 root UID 只读访问，secret 不进入 argv/env。

coturn 使用只读容器文件系统和 no-new-privileges。本机 Kiri runtime 下 --cap-drop=ALL 会使该镜像的 turnserver 执行报 EPERM，因此此 fixture 不使用该选项；这不是生产容器配置建议。coturn 日志写 /dev/null 并禁止 stdout log，工具仅输出固定 allowlist 字段，raw Docker 输出与报文不落盘。

实验覆盖旧密钥成功、coturn 切新后旧 issuer 凭据拒绝、新密钥成功、旧密钥回滚恢复、回滚拒绝新凭据，以及同密钥短期凭据到期拒绝。每次检查使用全新的 UDP socket/5-tuple，成功 allocation 必须验证事务 ID、FINGERPRINT、MESSAGE-INTEGRITY、relay 地址属性与有界 lifetime；401/438 的 nonce 流程按协议解析。401 拒绝可能没有可验证的 MESSAGE-INTEGRITY，报告会明确 unavailable_on_auth_rejection，不将 CRC 或事务匹配称为认证。

默认短 TTL 为 8 秒，仅用于有界本地等待；生产默认 600 秒不变。凭据由 Python fixture 按生产 turn.rs 的同一算法签发，而不是启动真实 Rust signaling process。实验不证明公网 DNS/TLS、防火墙、TURN-only nominated path、实际中继载荷或 ScreenBridge PAKE。即使本地全部通过，task 3.2 仍须等真实测试/预生产部署、真实信令签发和默认期限实测后验收。

实验结束执行容器和网络删除，并按本次唯一 label 检查无残留；报告 cleanup=completed 才能确认清理。失败输出只提供固定原因，不要求操作员打印秘密排查。

## 用真实 signaling 的本地测试部署

本地已有隔离的 Linux signaling binary 后，可运行：

    python3 deploy/connectivity/turn_rotation_signaling.py

该模式在另一个唯一 internal network 中运行实际 Rust signaling binary、coturn 和探测客户端。探测客户端用真实创建邀请 API 分别以 host/viewer 角色连接 signaling WebSocket，从各自的 PeerReady 获取随机 username 和 TURN 凭据；随后分别经真实 coturn Allocate 验证。username 不应在同一房间的 host/viewer 之间复用或比较相等。它不改变 signaling 的 600 秒默认 TTL，也不连生产 signaling。

完整演练约需十分钟。到期等待按最多 15 秒分段，进度只显示剩余秒数和两个服务是否运行。未预装 target/connectivity-smoke/release/screenbridge-signal、coturn 镜像或 Debian runtime 镜像时会 fail closed，不执行 pull。检查结束执行逐容器/network 清理并核验唯一 label 下没有残留。

默认模式会实际等待 Rust signaling 签发的默认 600 秒凭据到期并验证：到期前可分配，到期后使用全新 UDP 源端口的新 allocation 被 coturn 拒绝，再向仍运行的真实 Rust signaling 重新配对领取新凭据并验证 allocation 成功。--skip-expiry 仅供诊断，跳过默认过期检查且整体 ready 必须为 false，不能据此完成过期验收。

该模式能证明本机实际测试部署中的 signaling/coturn 密钥同步、半同步拒绝、回滚、双方600秒凭据过期和新会话凭据恢复；它仍未验证 TLS/WSS 终止、外部网络、ICE nominated TURN-only、ScreenBridge PAKE 或媒体 relay。当前随机 opaque username 模型的具体二进制摘要、源码 dirty 状态、UTC 时间和各阶段结果见 [当前轮换复验](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-turn-rotation-opaque-usernames-2026-12-13.md)。此前 [初始真实 signaling/coturn 轮换记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-turn-rotation-2026-12-13.md)保留旧用户名模型的原始哈希和结果。
