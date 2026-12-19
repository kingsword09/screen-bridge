# 本机真实 coturn relay-only 与 PAKE 复验

观察时间：2026-12-14T22:57:01Z（上海时间 2026-12-15 06:57）。源码 HEAD `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`，工作树含未提交改动。执行命令：

```sh
python3 deploy/connectivity/coturn_relay_probe.py
```

## 结果

脚本返回 exit code 0、`ready=true`、scope=`internal_real_coturn_selected_relay_pake_synthetic_payload`。唯一 Docker internal network 无 published ports，cleanup 完成。

- host 和 viewer 两侧 local/remote candidate counts 均为 `relay=2`、host/srflx/prflx/unknown 均为 0；双方 nominated local/remote type 均为 `relay`。
- PAKE 确认通过，双向加密 control 和 media payload 通过，40 KiB control fragmentation 通过。
- 新 invite 的错误 PAKE 在双方均被拒绝。
- signaling 使用当前 production binary loopback-only WS；coturn relay 是真实服务，不是 fake backend。

## 边界与哈希

- signaling binary SHA-256：`eea97181af6f1155e91c01ceed23dfc8dae543ee4533ac586a9b5bc85fc6cf70`。
- relay probe binary SHA-256：`1082e3d0f929c80389d6ce4e65add35468df32ec10673723c8f39d476c45afb0`。
- runner `coturn_relay_probe.py` SHA-256：`81cb73c63626fb50aa01cb4cb31079d6c0f250d3392ef88cac31a616c2f2c742`。

本记录证明本机 internal coturn nominated relay、ScreenBridge PAKE 和加密合成 payload 路径；`public_dns_wss_nat_physical_device_and_ui=not_checked`，不证明公网 DNS/WSS、外部 NAT、真实设备、UI、性能或生产部署。
