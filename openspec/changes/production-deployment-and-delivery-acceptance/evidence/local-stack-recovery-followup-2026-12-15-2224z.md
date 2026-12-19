# Disposable Compose readiness 与恢复复验

观察时间：2026-12-14T22:24Z（上海时间 2026-12-15 06:24）。源码 HEAD `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`，工作树含未提交改动（225 个 porcelain 条目）。Docker Engine `27.5.1`，Docker Compose `v5.8.0`。

执行命令：

```sh
python3 deploy/connectivity/local_stack_smoke.py --restart-checks
```

## 结果

脚本返回 exit code 0、`ready=true`、scope=`local_service_readiness_only`，并报告 `internet_dns_and_end_to_end_ice_turn_session=not_checked`。唯一随机标识的 Compose 项目已清理完成。

- signaling `/healthz`：pass，返回健康响应。
- Caddy TLS + WSS WebSocket 101：pass；这是本地内部 CA/loopback 握手，不是公网 WSS 或 DNS 验收。
- coturn STUN Binding readiness：pass；未执行 TURN allocation 或 ICE relay 会话。
- 删除 `TURN_SHARED_SECRET` 的错误配置：按预期被 Compose 拒绝。
- signaling container restart：pass；health 恢复，进程替换，旧 transport/一次性 invite/旧 room/未读取消息均未恢复，新 room 与消息成功；本机恢复耗时 3324 ms。
- signaling force-recreate：pass；同一组 ephemeral-state 检查通过，本机恢复耗时 10297 ms。

## 边界

这次复验只证明可丢弃本地 Compose 栈的服务健康、WSS 内部握手、coturn readiness 和内存态信令重启边界。它没有部署公网服务，也没有检查公开 DNS、ACME 证书、外部防火墙、TURN allocation、ICE direct/relay、PAKE 会话、真实设备或性能；生产任务 2.1–2.3 和最终 readiness 仍保持 pending。

脚本与部署输入哈希：`local_stack_smoke.py` `76dd2c524751abaf889d7da916fb48c115bca0ddbfa3e94701fd34f5e11133ba`；`probes.py` `6e90c4766039e3d797dda17883b3c54d966236c944b3318575b475fea0211311`；`compose.yml` `40b4ba5010dee401f20a20f8291dcad9504d492cb19de6acb9acdcf436a8b3a7`；`Dockerfile` `72e194543448bc6d46c5264d4dd8e5bc83cbd3bd5e0e563525a599948e0eb8e6`。
