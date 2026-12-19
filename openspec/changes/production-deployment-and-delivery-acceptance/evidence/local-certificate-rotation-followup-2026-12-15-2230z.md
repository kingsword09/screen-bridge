# 本机真实隔离证书轮换复验

观察时间：2026-12-14T22:30:04Z（上海时间 2026-12-15 06:30）。源码 HEAD `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`，工作树含未提交改动。执行命令：

```sh
python3 deploy/connectivity/certificate_rotation.py
```

## 结果

脚本返回 exit code 0、`ready=true`、scope=`local_internal_real_caddy_coturn_signaling_certificate_rotation`。唯一 internal Docker 网络无宿主 published ports，cleanup 完成，未操作用户服务。

- 使用临时 CA 签发 two-day old leaf 与 sixty-day renewed leaf；证书链、SAN、有效期和 preflight 临近到期 warning/fail 语义均通过。
- old leaf 阶段：真实 ScreenBridge signaling 两端 invite/peer-ready WebSocket 101 通过；真实 coturn TLS Allocate 与 MESSAGE-INTEGRITY 通过。
- renewed leaf 阶段：Caddy/coturn 重建后相同 signaling WSS 与 coturn TLS Allocate/MESSAGE-INTEGRITY 通过，实际 live leaf 与 staged certificate 匹配。
- 变更阶段确认 Caddy 和 coturn 被重建，signaling container 未重建；未恢复旧证书身份。
- rollback 阶段：旧证书下 signaling WSS、coturn TLS Allocate/MESSAGE-INTEGRITY 再次通过，live leaf hash 恢复。

## 范围与哈希

- signaling binary SHA-256：`eea97181af6f1155e91c01ceed23dfc8dae543ee4533ac586a9b5bc85fc6cf70`。
- rotation runner `certificate_rotation.py` SHA-256：`d915a5fc34e96dafcfff00d19a8b37d152ae601d03a9a772782a37e21377f986`。
- `preflight.py` SHA-256：`d5e1608533cf17828e586aff571e5b76d67de30e08d906adce258ad2e9788c57`。
- `turn_rotation.py` SHA-256：`845536414f8b0398ec740c74efe1e3c7557603af30a982544d06f80b6c255c16`。
- `turn_rotation_signaling.py` SHA-256：`758efeb0b8b199b6fbc34440066a7ec35b66d79480afdb1cfb78d84122fbc2c7`。

脚本只输出固定状态、布尔结果和构建哈希；临时 CA/private key、shared secret、邀请码、TURN credential、域名和证书指纹未写入报告。该演练证明本地真实 Caddy/coturn/signaling 证书替换与回滚，不证明 ACME 自动续期、公开 DNS、外部告警、生产部署或公网 ICE/PAKE 会话。
