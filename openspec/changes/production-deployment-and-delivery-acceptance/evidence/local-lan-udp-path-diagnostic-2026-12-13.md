# 已知 Mac 与 Android 的 LAN 路径局部诊断

当前两端 IP 层定向 ICMP 可达，但固定合成 UDP 双向都没有收到包，尚未获得真实 LAN direct ICE 新通过证据。此次记录按任务日期 2026-12-13 归档；证据采集时工具 UTC 为 2026-12-12T23:57:10Z。[JSON](local-lan-udp-path-diagnostic-2026-12-13.json) 记录真实返回、源码和 helper ELF 的 SHA-256。

## 定向范围与前置事实

目标为已连接设备中唯一 model=BKL-AL20、API29 的 HUAWEI，地址与序列号只在进程内存使用。Mac 和目标 Android 各有一个非 loopback、非 link-local IPv4，处于同一子网；Mac default route 对应该接口，Android route-to-Mac 成功。Mac 存在两个 DNS resolver 配置条目，但没有执行外部 DNS 或公网可达性测试。

仅向这两台已知设备互发两次 ICMP：Android→Mac 2/2、Mac→Android 2/2，退出码均为 0。没有扫描子网或发现其他端点。这项结果只证明 ICMP，不能替代 UDP、ICE 或应用会话。

Android shell 有 toybox/ip/ping/timeout，但没有 nc/netcat/busybox/python/curl/socat，toybox 不提供 nc applet。因此使用本地已有 NDK 27.2.12479018 的 aarch64-linux-android29-clang 编译极小 [C helper](../../../../deploy/connectivity/android_udp_probe.c)，通过 [Python runner](../../../../deploy/connectivity/android_udp_probe.py) 推送至唯一随机临时路径执行；没有安装 APK 或修改 App。

## 最终分阶段结果

Mac Python 与 Android ADB shell helper 各绑定自己枚举的本地非 loopback 接口和随机端口。双方 bind 成功。helper 先报告已绑定，runner 再发送阶段指令；即使尚未阻塞到 recv，已绑定 UDP socket 也可在内核接收队列等待。forward 阶段结束并读取报告后才开始 reverse，不混用阶段。

| 阶段 | 发送端 | 接收端 | 结果 |
|---|---|---|---|
| Android→Mac 固定合成字节 | Android sendto 返回完整长度 | Mac receive_seen=false，receive_timeout | Mac 没有收到包，因此没有发送 echo reply；Android 等 reply 也超时 |
| Mac→Android 固定合成字节 | Mac sendto 返回完整长度 | Android receive_seen=false，receive_timeout | Android 没有收到包，因此没有发送 echo reply；Mac 等 reply 也超时 |

两端没有收到任何 payload，因此 source_matches/payload_matches=false 表示“未收到，未验证”，不能解释为已经检测到源地址或内容不匹配。helper 对收到的包会分别核对源 IP/端口、长度和固定内容，只返回有限结果码，不输出原始包。没有 CRC 协议，也没有因 CRC 拒绝的证据。

此前一次仅报告复合 echo 布尔值的探针同样双向失败。为定位发送/接收边界，仅追加本表这一轮，之后停止本机路径试验，没有机械重复。两轮均 helper 正常退出，临时 binary 删除并核验不存在；已知 PID 的 /proc/exe 不再指向该临时路径，cleanup=completed。Mac socket 和宿主临时目录均已关闭/删除。

## 限制与下一门槛

此结果与 [本机 loopback/wildcard ICE 对照](local-direct-path-diagnostic-2026-12-13.md) 相符，但不能据此判定 TCC、系统防火墙、接入点策略或库实现是根因。Python/ADB shell helper 与 ScreenBridge App 是不同进程身份；ICMP 使用系统 ping，也不代表 App 的 UDP 访问权限。未修改权限、TCC、签名、防火墙、路由或网络配置，没有启动屏幕录制，也没有请求重新授权。

真实 LAN UDP 双向可达仍是后续 direct ICE 的外部条件。应在已知可达、可控的网络条件下重验，而不是更改 direct 合同掩盖当前失败。本记录不包含 ICE、PAKE、UI 路径标签、真实视频、时延、吞吐或性能通过结论。

最终 helper 源码 SHA-256 为 5111dcc78205579e6da9c2fa0ed887a68b6f6f938f176c27468d0c4cdcfbe650，ELF 为 3983f50119b79de4e99dcbdefeb15b50734ab42574c6ca1bef8d85a608dd89d2；runner 为 57a3a3b183a2012d150c96152d1296c1162d9e5367d725a50c80721227434eec。NDK 以 -O2 -std=c11 -Wall -Wextra -Werror 编译成功，Python py_compile 与接口/有限阶段字段检查通过；真实传输结果仍为失败。
