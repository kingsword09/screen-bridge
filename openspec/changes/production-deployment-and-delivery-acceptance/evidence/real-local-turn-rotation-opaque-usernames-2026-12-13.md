# 当前 TURN opaque username 的真实 signaling/coturn 密钥轮换复验

本记录复验每次签发随机 opaque username 后的 host/viewer 凭据、coturn 密钥同步、半同步拒绝、回滚及默认600秒过期。结构化检查和运行时哈希见[JSON](real-local-turn-rotation-opaque-usernames-2026-12-13.json)。此前轮换记录保留当时源码和用户名模型，作为历史证据。

## 范围与运行环境

- 2026-12-13T02:52:59Z 获得一组真实 signaling 签发的 host/viewer TURN 凭据；两端 username 是分别签发的随机 opaque 标识。coturn 接受 host 和 viewer 凭据，Allocate 成功响应的 MESSAGE-INTEGRITY 与 FINGERPRINT 均通过验证。
- 实际 Rust signaling binary SHA-256：`37530f298d6bdc7db53f0bdc2efc409c5d1761d7abb719d5ceed00f1358da470`。该文件与 TURN issuer 源码的分别哈希、当前分支/HEAD、脏工作树标记见 JSON；这不是 release tag 构建。
- Docker Server 27.5.1 的本地 Unix socket 上运行 coturn 4.6.3、真实 signaling 和探测容器。测试使用唯一 internal network，host 未发布端口，服务非 root、只读 rootfs，容器日志禁用。整个600秒凭据到期等待期间两服务持续运行。
- coturn 与 signaling 两方向半同步时，host/viewer 新凭据均以401拒绝；切换到新密钥后双方 allocation 成功且旧凭据均被拒；回滚后双方 allocation 成功，回滚拒绝新密钥签发的凭据。

## 到期与清理结果

host 与 viewer 凭据 expiry 均为 `2026-12-13T03:02:59Z`。在新 UDP 源端口上等待 **599.847秒** 后，于 expiry+2秒检查，两份旧凭据均被 coturn 以401拒绝。重新通过邀请API和两端 WebSocket 配对后，真实 signaling 签发的新 host/viewer 凭据均成功 allocation；测试期间未改时钟或覆盖600秒生产 TTL。

共20项运行检查全部通过。connectivity Python 测试52项通过；9项 OpenSpec strict 检查和 `git diff --check` 通过。401认证拒绝响应不含可验证的 MESSAGE-INTEGRITY，本报告不把错误码或事务标识称为认证证据。测试没有创建 permission、ChannelBind 或任何 relay payload。

运行结束时，探测器确认本次 label 对应的容器和 internal network 均已移除，随后 `docker ps` 也无残留容器。秘密由测试程序随机生成，不进入shell history、证据文件、命令参数、容器创建环境或日志；临时目录权限为0700、凭据和启动配置文件为0600。运行中的 signaling 服务进程会在其私有容器中读取共享密钥环境变量，因此该本地演练不代表生产秘密管理器、进程可见性或独立安全审阅已通过。

本地隔离部署证据支持 OpenSpec production 3.2；它不证明公网 DNS/TLS/WSS、防火墙、真实ICE nominated relay、PAKE/会话载荷、生产密钥托管或真实服务端升级/恢复验收。

## 复跑

```sh
python3 deploy/connectivity/turn_rotation_signaling.py
python3 -m unittest discover -s deploy/connectivity -p 'test_*.py' -v
```

该运行约需十分钟；进度只输出剩余秒数和服务运行状态。不要使用 `--skip-expiry` 作为3.2默认600秒到期验收。
