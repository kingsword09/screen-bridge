# 本机真实 signaling/coturn 600 秒凭据生命周期复验

观察时间：2026-12-14T22:50:23Z（上海时间 2026-12-15 06:50）。源码 HEAD `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`，工作树含未提交改动（225 个 porcelain 条目）。执行命令：

```sh
python3 deploy/connectivity/turn_rotation_signaling.py
```

## 结果

脚本返回 exit code 0、`ready=true`、scope=`local_test_deployment_real_signaling_coturn_rotation`，唯一 internal Docker 部署无宿主 published ports，cleanup 完成。

- old signaling/coturn：host 与 viewer 凭据均真实 Allocate 成功，MESSAGE-INTEGRITY 通过。
- old/new 半同步、new coturn 拒绝 old 凭据、rollback 半同步和 rollback 拒绝 new 凭据：均按预期 401 fail closed。
- 默认 signaling 凭据生命周期：`production_credential_lifetime_seconds=600`；实际等待 `600.609s`，签发至检查 `603.040s`。host/viewer 旧凭据均真实过期并被 coturn 401 拒绝。
- expiry 后重新配对取得的新 host/viewer 凭据均重新 Allocate 成功并通过 integrity。
- `private_test_deployment_isolation` 与 cleanup：pass。

## 边界与哈希

- signaling binary SHA-256：`eea97181af6f1155e91c01ceed23dfc8dae543ee4533ac586a9b5bc85fc6cf70`。
- `turn_rotation_signaling.py` SHA-256：`758efeb0b8b199b6fbc34440066a7ec35b66d79480afdb1cfb78d84122fbc2c7`。
- `turn_rotation.py` SHA-256：`845536414f8b0398ec740c74efe1e3c7557603af30a982544d06f80b6c255c16`。

脚本未输出 shared secret、用户名、TURN credential、邀请码、地址或原始日志；这是本地隔离测试部署，不是公网、生产 secrets manager、ICE nominated relay、PAKE/media payload 或独立安全审阅证据。
