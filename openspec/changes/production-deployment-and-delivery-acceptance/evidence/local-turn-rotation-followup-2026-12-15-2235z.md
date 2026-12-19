# 本机真实 signaling/coturn shared-secret 轮换复验

观察时间：2026-12-14T22:35Z（上海时间 2026-12-15 06:35）。源码 HEAD `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`，工作树含未提交改动。执行命令：

```sh
python3 deploy/connectivity/turn_rotation_signaling.py --skip-expiry
```

## 结果

脚本返回 exit code 1，`ready=false` 是因为显式 `--skip-expiry` 只做轮换诊断，`default_lifetime_expiry` 按设计为 `not_checked`；其余隔离 shared-secret 轮换检查全部 pass，cleanup 完成。

- 生产 signaling Rust binary 真实签发的 old host/viewer 凭据均能在 coturn 分配并通过 response integrity 校验。
- old signaling + new coturn 半同步：host/viewer 均以 401 拒绝。
- new signaling + new coturn：host/viewer 均能分配并通过 integrity；new coturn 对 old host/viewer 凭据均以 401 拒绝。
- rollback signal first-half 半同步：host/viewer 均以 401 拒绝；完整 rollback 后 host/viewer 均能分配，new 凭据均被 old coturn 拒绝。
- private test deployment isolation：pass；未发布宿主端口，cleanup 完成。

## 边界与哈希

- signaling binary SHA-256：`eea97181af6f1155e91c01ceed23dfc8dae543ee4533ac586a9b5bc85fc6cf70`。
- `turn_rotation_signaling.py` SHA-256：`758efeb0b8b199b6fbc34440066a7ec35b66d79480afdb1cfb78d84122fbc2c7`。
- `turn_rotation.py` SHA-256：`845536414f8b0398ec740c74efe1e3c7557603af30a982544d06f80b6c255c16`。

脚本未输出 shared secret、用户名、TURN credential、邀请码、日志原文或地址；测试只覆盖本机隔离部署。因为跳过了实际 600 秒 expiry 等待，本记录不证明默认生命周期到期行为，也不证明公网、ICE/PAKE、relay payload、生产 secrets manager 或独立审阅。
