# 本机脚本、连接配置与 OpenSpec 复验（2026-12-14）

本记录绑定 dirty 工作树分支 `codex/self-hosted-connectivity`、HEAD
`abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`，
Python 3.15.2。它是当前主机上的回归记录，不是该 HEAD 的远端 CI、发布包、设备或公网证据。

## 复验结果

- `python3 -m unittest discover -s tools -p 'test_*.py' -v`：**168 项通过，0 失败**。
- `python3 -m unittest discover -s deploy/connectivity -p 'test_*.py' -v`：**53 项通过，0 失败**。
- `docker compose --env-file deploy/connectivity/.env.example -f deploy/connectivity/compose.yml config --quiet`：退出码 0，只证明示例配置可解析。
- `openspec validate --all --strict`：**10/10 项通过**。
- `git diff --check`：通过。
- OpenSpec 当前未归档任务为 **58/85 项完成，27 项未完成**。活动 change：compatibility 7/15、media 6/11、mobile-host 5/9、mobile trackpad 5/6、production 6/15。

测试范围覆盖媒体测量/codec 离线工具、发布产物身份/清单、依赖 inventory、connectivity 预检和协议 probe 的 fixture 边界。测试通过不表示对应设备、服务或协议 endpoint 已成功运行。

## 仍未验收的外部门槛

2026-12-14T16:09Z 新生成的脱敏 production preflight 仍为 `ready=false` / `static_configuration_only`：operator `.env`、必填 DNS/WSS/TURN 值、外部 IPv4、证书路径和 TURN shared secret 缺失或无效；Compose 文件与端口声明通过。证书有效期阈值项 pass 只证明阈值参数合法，不代表实际证书有效。公网 DNS/WSS、TURN allocation、ICE/PAKE 为 `not_checked`。完整报告见[current preflight follow-up](current-production-preflight-followup-2026-12-14-1603z.json)。没有部署生产服务或测试外网会话。Windows 原生 runner、受支持设备上的签名升级、macOS Screen Recording 授权 bundle、真实 4K/高刷媒体、真实 RDP/RFB endpoint，以及非实现作者安全审阅均仍 pending。

RDP 候选依赖仍锁定 `ironrdp-connector 0.12.0` 路径；`0.13.0` 临时升级因其源码引用的 PDU API 不在已声明的 `ironrdp-pdu 0.11.0` 中而失败。当前 RSA advisory 未 suppression，产品 gate 关闭；完整依赖响应与 crate 哈希见[兼容性记录](rdp-rsa-ironrdp-013-compatibility-2026-12-14.md)。

本次没有触达设备或公网 endpoint。生产任务 5.1、5.2、5.3 不因本机测试通过而完成；发布准备度继续 pending。
