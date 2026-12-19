# 真实 signaling 与 coturn 的本地 600 秒密钥轮换

## Scope

2026-12-13（Asia/Shanghai），在唯一命名的 internal Docker network 中运行当前源码构建的 Rust signaling、coturn 4.6.3 和独立探测客户端；未发布宿主端口，未访问用户生产服务、公网 DNS 或互联网 endpoint。

这是实际测试部署，TURN REST 凭据由真实 Rust signaling 生成。主机先通过真实 HTTP invite API 创建邀请，再分别以 host、viewer 身份完成真实 WebSocket 配对，取得双方一致的 PeerReady TURN 凭据，并通过认证 API 验证 TURN 凭据 refresh。线上 signaling 600 秒默认 TTL 未修改。

## Results

12 项检查全部通过：

1. 旧 signaling/coturn 密钥对生成的新凭据成功完成真实 coturn Allocate。
2. coturn 切到新密钥、signaling 仍使用旧密钥时，旧 signaling 新签发的凭据被新 coturn 拒绝。
3. signaling 与 coturn 同步切到新密钥后，新凭据成功，旧凭据被拒绝。
4. 反向半同步（signaling 回到旧密钥、coturn 仍为新密钥）被拒绝；两服务回滚到旧密钥后，新签发凭据恢复可用，新密钥凭据仍被拒绝。
5. 回滚后的真实 signaling 签发一份默认 600 秒凭据；服务与分配状态持续运行。凭据到期 Unix 时间为 **2026-12-12 17:08:15 UTC**。在到期之后 2 秒、从签发开始共 **602.355 秒**时，用全新 UDP socket/源端口发起的 coturn allocation 被拒；等待阶段实测 **601.423 秒**。随后再次通过真实 invite、双角色 WebSocket 配对取得新凭据，新 allocation 成功。
6. 所有成功 allocation 校验了事务 ID、STUN FINGERPRINT、MESSAGE-INTEGRITY、XOR-RELAYED-ADDRESS 与 lifetime。401 认证拒绝未提供可验证 MESSAGE-INTEGRITY，证据只记拒绝结果，未把 CRC 或事务关联描述成认证。
7. internal network、容器身份重建、无 published host ports、非 root 账户、只读 rootfs、禁用容器日志、临时配置权限和容器退出清理均已验证。

结构化结果：[real-local-turn-rotation-2026-12-13.json](real-local-turn-rotation-2026-12-13.json)。检查脚本和9项定向协议回归见 [turn_rotation.py](../../../../deploy/connectivity/turn_rotation.py) 与 [test_turn_rotation_signaling.py](../../../../deploy/connectivity/test_turn_rotation_signaling.py)。

## Reproducibility and secret handling

本实验使用提交 829ea1a7fd872d705d9794ce0bc5ec7f8b9e9eadfb7b76e29b52635fbd3f9b46 基线上的未提交工作树，signaling 二进制由 Docker 内 rust:1.91-bookworm 执行 cargo build --locked --release -p screenbridge-signaling 构建。报告记录 Cargo.lock 和二进制 SHA-256；worktree dirty，且 tracked diff hash 不包含 untracked files，因此该 hash 本身不能重建整个源码工作树。此二进制并非 tag release。

新旧随机密钥不进入命令行参数、Docker 创建时的 environment、终端输出、仓库或 artifact；只写入权限 0600 的临时配置并由信令进程运行时读取。容器日志使用 none driver；不保存邀请码、TURN username/password、nonce、raw HTTP/WS、报文或屏幕/relay payload。运行时信令进程需要暂时持有共享密钥以履行职责；本检查验证它未进入 argv、创建时容器环境、日志和持久产物，而不是宣称容器管理员无法 inspect 运行中的进程。

## Remaining acceptance

该测试部署证明生产 Rust issuer 与真实 coturn 在隔离网络中同步轮换、双向半同步失败、回滚和 600 秒到期行为；它不证明公网 TLS/WSS、外部 TURN allocation、ICE nominated TURN-only 路径、ScreenBridge PAKE、媒体中继、生产 secrets manager、证书/日志平台或独立安全评审。请继续将其与公网 direct/relay 和生产部署验收分别记账。
