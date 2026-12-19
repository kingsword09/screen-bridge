# 随机opaque TURN username 的真实 coturn relay-only / PAKE 复验

本记录为2026-12-13任务快照，执行UTC见[JSON](real-local-coturn-opaque-turn-username-2026-12-13.json)。它专门复验这次 TURN username 改动；之前的[relay初始化与候选路径修复记录](real-local-coturn-relay-pake-2026-12-13.md)保留其原始源码与binary绑定，供历史诊断使用。

## 本次证据

实际运行真实 coturn 4.6.3、当前 Rust signaling binary 和 production join_host/join_viewer，位于唯一Docker internal network、无published ports。真实配对令牌与TURN credential通过local-only signaling签发；username采用到期时间加每次签发新生成的128-bit随机opaque id，不含邀请码。真实ICE被强制 relay-only，双端实际selected local/remote均Relay；四份actual SDP中各两条relay candidate，host/srflx/prflx/unknown均为0。PAKE、双向v3 control、40KiB fragment/reassembly、双向synthetic media及strict typed wrong-password拒绝通过。runner返回ready=true、cleanup=completed。日志/报告未包含username、credential、invite、SDP、地址或媒体。

这证明新REST username格式获当前coturn接受并完成内部合成ScreenBridge会话，不能外推到公网/WSS、NAT/firewall、多设备、真实视频、UI路径或性能。未在username更新后重跑约600秒credential expiry/paired-secret rotation演练；既有轮换演练保留旧credential策略的历史范围。

## 复跑

先按[README](../../../../deploy/connectivity/README.md)用本机Rust 1.91 Linux target构建screenbridge-signal和coturn_relay_probe，再执行：

~~~sh
python3 deploy/connectivity/coturn_relay_probe.py
~~~

源码、runner与两个ELF的SHA-256都在JSON中逐项记录。本轮没有改变依赖锁文件、权限、TCC、签名或生产deployment设置；所有临时容器与network由runner按label清理并核验。
