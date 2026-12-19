# 本地 coturn 共享密钥轮换实验

## Scope

2026-12-13，使用当前未提交工作树的 deploy/connectivity/turn_rotation.py，本地 Docker Server 27.5.1/Kiri、coturn 4.6.3 arm64 与 Python 3.12 slim 容器。coturn 镜像 ID 为 sha256:6f60790b4fdf16628d0e1f722b316773234ae243a34766f7f3b3fb7e79431d8f。实验创建随机唯一的 internal Docker network，没有 host 端口映射，也没有操作生产服务或真实 operator 配置。

结果范围为 local_disposable_coturn_allocation_only。短期凭据由 Python fixture 采用生产 TurnCredentialIssuer 相同的 timestamp:opaque-id、HMAC-SHA1、Base64 算法生成；**没有执行真实 signaling process 的签发/同步切换**。fixture TTL 为 8 秒，生产默认 600 秒不变，因此本记录不能证明真实信令、默认期限、测试/预生产部署或公网会话验收。task 3.2 保持未完成。

## Commands

    python3 deploy/connectivity/turn_rotation.py
    python3 -m unittest discover -s deploy/connectivity -p 'test_turn_rotation.py' -v
    python3 -m unittest discover -s deploy/connectivity -p 'test_*.py'

## Observations

| 检查 | 真实 coturn 结果 | 证据边界 |
|---|---|---|
| 旧密钥对 | 新 Allocate 成功 | 校验响应事务、FINGERPRINT、MESSAGE-INTEGRITY、relay 地址与 lifetime |
| coturn 更新而 issuer 仍旧 | 旧凭据新 Allocate 返回 401 | 只记本地拒绝；该 401 未提供可验证 MI，不称为完整认证响应 |
| 同步使用新密钥 | 新凭据新 Allocate 成功 | 使用重建后的 coturn 容器，确认 container identity 改变 |
| 回滚旧密钥 | 旧凭据重新 Allocate 成功 | 不恢复旧 allocation，使用新 socket/5-tuple |
| 回滚后新密钥凭据 | 返回 401 | 证明错配新凭据不能建立新 allocation |
| 短期凭据到期前 | Allocate 成功 | 8 秒 fixture，非生产 600 秒 |
| 短期凭据到期后 | 等待 expiry+2 秒后新 Allocate 返回 401 | 没有修改宿主或容器时钟；等待每段最多一秒 |
| 清理 | cleanup=completed | 本次 label 下容器与 network 均不存在 |

工具有 9 项针对性回归，覆盖真实 REST 算法语义、受认证成功路径、缺失/错误 MI、nonce 438 重试需认证、错误事务与 fingerprint、截断/重复字段、relay 属性约束、HMAC 后未认证字段拒绝、固定输出 allowlist 与 TTL 边界。fixture 测试不替代真实 coturn 实验。

成功响应的 MESSAGE-INTEGRITY 只认证其之前的属性；工具拒绝把关键 allocation 属性置于 MI 之后的报文。401 拒绝若没有 MI，会明确标为 unavailable_on_auth_rejection；CRC FINGERPRINT 不是密码学认证。实际 coturn 的所有成功响应均标 verified，拒绝响应均标 unavailable_on_auth_rejection。

## Secret and resource handling

新旧随机密钥仅存在进程内存及临时 0600 配置，临时目录 0700；coturn 以同文件 UID 非 root 运行，secret 不写入 argv、environment、Git、stdout、shell history 或 artifact。容器日志关闭，报文、nonce、用户名/密码和原始 Docker 日志不保存；只有固定检查名、通过/失败与原因输出。

首次本机启动发现 Kiri 在 --cap-drop=ALL 下无法执行镜像 turnserver（EPERM）。去除此 fixture 的不兼容选项后，保留非 root、只读文件系统、no-new-privileges、internal network 和无端口暴露，完整 allocation 实验成功；未更改生产 Compose 安全选项。

## Remaining acceptance

仍需在真实测试/预生产环境同步切换真实 signaling/coturn、验证真实默认 600 秒凭据、新旧 allocation、错误半同步回滚、TURN-only nominated relay 和 ScreenBridge PAKE，并检查生产日志/进程环境可见性。该实验没有创建 peer permission、ChannelBind 或 relay payload，不能声明中继媒体、ICE direct/relay、公网或独立安全审阅通过。操作步骤见 [轮换手册](../../../../deploy/connectivity/TURN-ROTATION.md)。
