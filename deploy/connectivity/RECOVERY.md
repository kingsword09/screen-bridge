# 信令重启与本地恢复检查

信令邀请、房间和 SDP/candidate 队列只存在于进程内存。重启服务会中断现有信令 WebSocket；运维恢复后必须创建新邀请并重新完成 ICE 与 ScreenBridge PAKE，不能从旧邀请恢复会话。`/healthz` 成功只证明信令 HTTP 进程可响应。

## 可复跑的本地演练

在仓库根目录执行：

```sh
python3 deploy/connectivity/local_stack_smoke.py --restart-checks
```

脚本只接受本地 Unix socket Docker context；它创建唯一的 `screenbridge-smoke-*` Compose project，使用私有临时目录中的测试密钥、证书、`.env` 和 Caddy 内部 CA。宿主端口使用 loopback 动态端口，coturn 使用隔离 bridge 网络。宿主环境中的 ScreenBridge、TURN 和 smoke 变量不会进入临时配置。脚本保留的 Rust 编译缓存位于忽略的 `target/connectivity-smoke/`，不包含测试邀请或运行时秘密。信令 builder/runtime、UID 和 BuildKit 路径的覆盖限制见 [README](README.md#local-service-readiness-probes)。

在三个独立 readiness 探测及缺少 TURN secret 的配置拒绝检查通过后，脚本依次执行两种操作：

1. `docker compose restart --timeout 3 signaling`：重启信令容器，因此也替换作为 PID 1 的信令进程。脚本检查容器 `StartedAt` 改变。
2. `docker compose up --detach --no-deps --force-recreate signaling`：重建信令容器，脚本检查容器 ID 和 `StartedAt` 都改变。此操作使用本次演练构建的同一信令二进制，不是重新构建镜像。

每种操作前创建一个未使用邀请和一个已经配对的房间；host 发送 synthetic SDP，再通过 ping/pong 确认服务已处理此前发送的帧，刻意不读取 viewer 的该条消息。操作后逐项检查：

- `/healthz` 恢复，并记录从发出容器操作到恢复的毫秒数。
- 旧 host/viewer transport 均关闭；旧连接中已经写入 TLS/TCP 的消息可在关闭前被读出，这不算房间恢复。
- 旧未使用邀请和旧房间再次加入时均返回“邀请码不存在或已使用”，不允许重连旧房间。
- 新邀请可以配对并转发新的 synthetic SDP；接收端先得到新房间的 `peer_ready`，再得到新的 offer，不重放旧消息。该项是外部可观察的未恢复/未重放检查，不声称能够检查已终止进程的内存内容。

报告只包含检查状态、固定的中文提示与耗时；不包含邀请码、TURN 凭证、密钥、证书内容和 SDP。任何失败使脚本退出码非零。最终 `cleanup: completed` 表示已执行并成功完成该唯一项目的 `down --volumes --remove-orphans`。若出现 `needs_operator_check`，先以 `docker compose ls` 定位本次 `screenbridge-smoke-*` 项目，再只清理该项目的容器与卷；不要执行全局 prune。

## 生产环境运维步骤

生产维护须由拥有部署、DNS、证书和真实网络设备的操作员执行；本地演练不自动操作生产主机。安排维护窗口，先通知使用者现有连接将中断，再在部署目录操作：

```sh
docker compose --env-file .env -f compose.yml restart signaling
```

若需要重建容器（例如运行参数或镜像已更新），使用：

```sh
docker compose --env-file .env -f compose.yml up -d --no-deps --force-recreate signaling
```

先检查 signaling health，再检查经受信任证书的 Caddy WSS 和 coturn readiness；然后创建新邀请，从两个获准的真实网络完成 direct ICE 和 relay-only 会话。旧邀请、旧房间与旧 SDP/candidate 不能恢复；客户端需向使用者说明中断并要求重新邀请。记录实际操作、版本/镜像、恢复时间及每条路径结果，未做的路径保留未验证。不要把 health 或 STUN Binding 成功写为公网远控通过。

若 health 未恢复，停止发起新会话，检查信令进程和 Caddy 上游；若 coturn 不 ready，检查版本支持的参数、证书访问与监听端口。回滚时只恢复已知的上一版镜像/配置；私钥和 TURN shared secret 经操作员的私密渠道恢复，不复制进命令输出或仓库。即使回滚成功，旧内存房间也已消失，仍需新邀请。TURN 密钥/证书轮换和真实公网容器/主机重启属于 OpenSpec 的独立生产验收项。

HTTPS 与 TURN TLS 的到期窗口、更新及证书/私钥成对回滚步骤见 [证书续期检查](CERTIFICATES.md)。该检查把即将到期的证书分别标为 warning 并使 readiness 失败；信令 health 和本地恢复通过不能替代证书或外部会话检查。
