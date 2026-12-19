# 2026-12-12 本地信令恢复记录

## 环境与覆盖范围

- 源码基线：`829ea1a` 加当前未提交的 connectivity readiness/recovery 工具与 Compose 修正；不是发行镜像验收。
- 开发环境：macOS 27.2.1，arm64，本地 Kiri Docker Unix socket；Docker Engine 27.5.1、Compose v5.8.0。
- 信令：使用仓库 Dockerfile 固定的 `rust:1.91-bookworm` 容器构建当前源码，将产物挂载到 `debian:bookworm-slim` 容器，UID 10001。本次没有通过 BuildKit 的双阶段镜像构建/打包路径。
- Caddy 使用仓库 `Caddyfile.example`，测试 DNS 为 localhost、内部 CA；coturn 使用 4.6.3，临时改用隔离 bridge 和明确监听地址。宿主端口均为动态 loopback 映射，避开现有 80/443 与 UDP relay 端口占用。
- 所有邀请与 synthetic SDP 仅存于探测进程内存。临时 `.env`、测试密钥与证书在私有临时目录生成，运行后删除；该文件不包含其内容。
- 结果范围为 `local_service_readiness_only`；公网 DNS/HTTPS/WSS、真实 TURN allocation、ICE direct/relay、ScreenBridge PAKE 与真实生产主机恢复均为 `not_checked`。

## 执行与结果

执行命令：

```sh
python3 deploy/connectivity/local_stack_smoke.py --restart-checks
```

| 检查 | 结果 | 证据边界 |
|---|---|---|
| signaling `/healthz` | pass | HTTP 200 与健康 JSON |
| Caddy WSS | pass | 内部 CA 验证与一次性探测邀请的 WebSocket 101 |
| coturn readiness | pass | 隔离网络内收到匹配 transaction 的 STUN Binding 响应；无 TURN allocation |
| 缺少 TURN secret | pass | 仅删除该变量后的其余相同配置被 Compose 拒绝 |
| signaling container restart | pass | StartedAt 改变；旧两个 transport 关闭；旧未使用邀请及旧房间被拒绝；新邀请配对与新 offer 成功，无旧消息重放 |
| signaling force-recreate | pass | 容器 ID 与 StartedAt 均改变；与 restart 相同的失效/恢复不变量通过 |
| 清理 | pass | `cleanup: completed`；结束后无该 smoke 项目的容器和临时卷 |

初次完整执行记录的 health 恢复耗时（含 Compose 操作执行时间）为 restart 3387 ms、force-recreate 10353 ms。这是单次本机观测，不能作为生产恢复 SLA。信令进程作为容器 PID 1 被替换；未额外在容器内执行进程管理器或独立 kill/relaunch。

在错误配置 fixture 改为只删除 secret 一行、并隔离宿主环境变量后，复跑同一命令仍全部通过；第二次耗时为 restart 3390 ms、force-recreate 10444 ms，`cleanup` 仍为 `completed`。

重启前 host 已发送 synthetic offer 并完成 ping/pong barrier，viewer 刻意不读该 offer；旧 transport 在重启后可排空已经写入 TLS/TCP 的旧数据，但旧 room code 再次加入必须返回“邀请码不存在或已使用”。新房间先收到 `peer_ready`，随后只收到本次新 offer。这个外部结果证明旧房间未恢复和消息未重放，不直接检查已退出进程的内部队列。

## 工具验证

- `python3 -m unittest discover -s deploy/connectivity -p 'test_*.py' -v`：13 项通过，含帧拆包、客户端 mask、异常/过大帧拒绝、旧 transport 关闭与 timeout 区分及 secret-safe 故障提示。
- `docker compose --env-file deploy/connectivity/.env.example -f deploy/connectivity/compose.yml config --quiet`：通过。
- OpenSpec strict 与 `git diff --check`：通过。

操作步骤与失败恢复指导见 [中文运维手册](../../../../deploy/connectivity/RECOVERY.md)。公网/轮换/生产恢复由 change 的 2.x、3.x 任务继续追踪。
