# HTTPS 与 TURN TLS 证书续期检查

signaling 的 HTTPS/WSS 证书由 Caddy 管理，TURN TLS 的证书与私钥由操作员的证书自动化提供。两个服务必须分别监测；Caddy health 或 signaling `/healthz` 不能说明 TURN TLS 证书有效。以下步骤适用于操作员拥有的测试/预生产或生产部署，本地 fixture 不执行这些生产操作。

## 到期窗口与 readiness

在部署目录执行静态检查，将实际的 signaling full-chain 证书副本路径传入：

```sh
python3 preflight.py \
  --env-file .env \
  --https-cert /private/tmp/screenbridge-signal-fullchain.pem \
  --turn-cert certs/fullchain.pem \
  --turn-key certs/privkey.pem \
  --cert-min-valid-days 14
```

`--cert-min-valid-days` 是 1–3650 的整数天数，默认 14。证书剩余有效期必须超过窗口才通过；窗口内到期时对应 `https_certificate` 或 `turn_certificate` 返回 `status: fail`、`reason: certificate_expires_soon`、`severity: warning`，整体 `ready` 为 false，退出码非零。已过期、尚未生效、SAN 不匹配、证书缺失或无法解析分别给出独立原因及中文提示。两服务结果互不替代；报告不包含域名、SAN、证书正文、私钥或密钥值。

这是检查时刻的本地文件状态，不会自行发送告警或证明外部服务已使用该文件。操作员需用现有调度/监控周期性执行，并以非零退出码告警、只保留脱敏 JSON；安排频率应留足续期与回滚时间。不要将告警输出改成 `.env`、证书正文或 `docker compose config` 的完整展开结果。

## 续期前的检查

1. 确认目标版本、环境与维护窗口；保留上一组仍有效且对应私钥匹配的证书，保存在操作员的私密备份渠道，限制访问权限。不得备份到 Git、CI artifact、聊天或常规日志。
2. 分别检查 signaling 与 TURN 的现有链、SAN、有效期和实际服务证书。静态 preflight 验证文件；外部 TLS 探测需另行验证信任链、主机名与服务实际呈现的叶证书。仅记录“通过/失败”和证书角色，不记录私钥或操作员域名。
3. 在测试/预生产设备分别验证 WSS 101 握手与 TURN TLS；TURN TLS 握手或 STUN Binding 成功仍不等于 TURN allocation/relay。把 direct ICE、TURN-only 和 ScreenBridge PAKE 会话单独记录。

## 更新 signaling 与 TURN

Caddy 自动 HTTPS：检查当前证书自动化的 DNS/HTTP challenge、存储持久卷与续期结果。让 Caddy 使用其正常自动续期流程；不要为使检查通过清空证书存储或降低客户端 TLS 校验。续期后，重新取得实际服务的 signaling full-chain 副本运行 preflight，并从受信任外部客户端验证 WSS。自动续期已配置不能当作证书已更新的证据。

TURN：把新 full chain 与匹配私钥放到操作员私密 staging 目录，先运行 preflight 指向这两份新文件。保留正确的文件权限，再在维护窗口用操作员已有的证书发布工具替换 `certs/fullchain.pem` 和 `certs/privkey.pem`。配对替换完成前不要 reload/restart 服务；随后仅重启 coturn：

```sh
docker compose --env-file .env -f compose.yml restart coturn
```

本 Compose 挂载证书目录而非单个文件；仍须检查运行容器可读取新文件。更新后分别验证：静态 SAN/有效期与私钥匹配；外部客户端可验证的 TURN TLS；新短时凭证可完成 allocation 和 relay-only 会话。Caddy 更新也需检查服务实际叶证书变化和新 WSS 会话。记录各步骤的版本、时间、成功/失败及未测原因。

## 失败与回滚

若 preflight 报即将到期、过期、未生效或 SAN 不匹配，readiness 保持失败；不要降低 `--cert-min-valid-days` 来掩盖续期失败，也不要关掉 TLS/主机名校验。若新文件静态检查通过但外部 WSS/TURN TLS 失败，先区分证书链、主机名、服务未重载、文件访问与 DNS/路由问题，再使用上一组仍有效的证书与匹配私钥回滚。

TURN 回滚：通过同一私密发布工具恢复完整的上一组证书/私钥，检查匹配后重启 coturn，再重新运行静态检查和真实 TURN TLS/allocation/relay-only 验收。Caddy 回滚按操作员已验证的 Caddy 存储备份/证书自动化恢复流程执行，保留存储一致性；不要把 TURN 私钥复制给 Caddy。旧证书已过期或身份不匹配时不能作为可用回滚。

恢复后仍须创建新会话验证；正在使用旧 TLS 连接的客户端不能证明更新成功。最终证据应区分本地文件检查、实际 TLS、WSS、TURN allocation 与 ICE/PAKE。独立的生产续期/回滚演练和临近到期告警投递未完成前，OpenSpec task 3.3 保持未完成。

## 本地 fixture 的覆盖范围

```sh
python3 -m unittest discover -s deploy/connectivity -p 'test_preflight.py' -v
```

测试在临时目录生成有效和临近到期的自签证书，使用推进的检查时钟覆盖过期结果；WSS 与 STUN-over-TLS 的 loopback 协议 stub 通过正常 CA/主机名校验，实际验证旧证书→新证书→旧证书回滚时连接仍可建立且证书指纹切换。stub 不运行 Caddy/coturn，不包含真实 ACME 续期、TURN allocation、生产证书链、外部网络或用户服务操作，不能当成这些项目的通过证据。

## 真实隔离服务证书演练

仓库另提供 certificate_rotation.py，使用本机已有的 Caddy 2.10、coturn 4.6.3、Python probe 与当前源码构建的 Linux signaling ELF。该脚本仅接受本地 Unix Docker context，创建唯一 internal Compose 网络且无宿主 published ports；不会操作用户服务或获取生产证书。

在准备好本地镜像和 signaling Linux ELF 后，于仓库根目录运行：

    python3 deploy/connectivity/certificate_rotation.py

脚本生成临时 CA 和 old/new 叶证书，在旧证书、替换新证书和回滚旧证书三个阶段分别验证实际 TLS 服务的信任链、SAN、有效期和 leaf 指纹。WSS 经过真实 Rust signaling invite 与两端 WebSocket 101/peer_ready；TURNS 使用该 signaling 返回的凭据完成真实 Allocate 并验证 MESSAGE-INTEGRITY。更新与回滚均成对替换 cert/key、只重建 Caddy/coturn 并核对容器身份，最后清理唯一项目并确认无残留。

结果仅包含固定状态、布尔值及构建/脚本哈希；临时私钥、shared secret、邀请码、TURN credential、域名和证书指纹均不会写入报告。启动失败最多附加服务角色、allowlist state 和数字 exit code。旧证书仍有效但临近到期的回滚会继续触发 readiness warning；不得通过降低检查窗口来掩盖此情况。

本机实测见 [真实隔离服务记录](../../openspec/changes/production-deployment-and-delivery-acceptance/evidence/real-local-certificate-rotation-2026-12-13.md)。该演练是人工测试证书替换，不证明 ACME 自动续期、外部告警投递、真实生产 DNS 或公网会话。
