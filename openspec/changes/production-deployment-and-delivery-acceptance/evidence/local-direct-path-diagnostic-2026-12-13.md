# 本机 direct ICE 路径局部诊断

此次诊断只区分同一台 Mac 的 loopback 与通配接口路径；结果为 partial，不能记为真实公网 direct 通过。任务归档日期为 2026-12-13；采集证据时工具 UTC 为 2026-12-12T23:19:20Z。结构化结果见 [JSON](local-direct-path-diagnostic-2026-12-13.json)。

## 触发与边界

主线程在本机运行 internet-transport 全量测试后发现 `self_hosted_signaling_completes_direct_ice_and_both_data_channels` 的 DataChannel open timeout；单独串行复测仍失败。loopback 本地 peer 单测和 relay 单测通过。为区分信令与底层候选路径，新建独立 [direct_path_probe.rs](../../../../crates/internet-transport/examples/direct_path_probe.rs)，调用 production `create_offer`、`accept_offer`、`finish_offer`、`finish_answer`，只更换传入的本地 bind 模式。没有修改 production direct 合同。

此独立诊断没有 signaling、PAKE、远端设备、真实视频或 UI；control echo 是 DTLS DataChannel 内固定合成字节，尚未进入 ScreenBridge PAKE/v3 AEAD。不能把 control echo 通过记为已认证应用会话。输出仅含固定阶段、候选类型计数与 actual selected-path 布尔值，不含地址、SDP 或原始错误。

## 结果

| 模式 | offer/answer 候选计数 | 实际结果 |
|---|---|---|
| loopback | 均 host=2，srflx/prflx/relay/unknown=0 | 双端 selected path 为 Direct，合成 control echo 成功，正常关闭 |
| wildcard | 均 host=2，srflx/prflx/relay/unknown=0 | 建立 offer/answer 与 gathering 完成；`finish_offer` 阶段失败，未获得成功的 selected path 或 control echo |

源码对照确认 direct 使用的显式 `SettingEngine::default()` 与 webrtc 0.21.3 `PeerConnectionBuilder::default()` 的 setting_engine 相同；`with_setting_engine` 仅赋值，没有额外初始化。direct mDNS 模式保持原默认。webrtc 的 wildcard bind 会枚举非 loopback、非 link-local 接口；loopback 模式直接使用 loopback socket。上述观察支持把问题继续定位到本机非 loopback 候选通路，不能单独证明 TCC、防火墙或库缺陷是根因。

另用系统 Python 做一次只面向自身接口的 UDP 对照：仅在内存读取本机 IPv4 地址，排除 loopback/link-local/unspecified，对每个地址先成功 bind 两个随机端口，再发送固定合成字节到同机另一个 socket。发现 1 个非 loopback IPv4、双 socket bind 成功，但首个 receive 在 1 秒内未收到数据。没有发送至外部 peer，也没有输出地址。Python 与 Rust 是不同进程身份，因此该结果不能证明 Rust 的系统权限状态；它只佐证当时本机非 loopback 自通信存在失败。

## 版本与复跑

Mac 为 macOS 27.2.1 arm64，探针以 Rust 1.97.1 dev profile 构建。源码 SHA-256 为 `5169bfdccd27f1c534a57981c2c6eeee2b790fc185cbdf42ecce35ee281561ee`，binary 为 `460e7f33bc73ae32e02eea379062c1dbaa831349287098d8f27251eeddbfd280`。两个模式按顺序执行，报告各取一次真实结果：

```sh
cargo build --locked -p screenbridge-internet-transport --example direct_path_probe
target/debug/examples/direct_path_probe loopback
target/debug/examples/direct_path_probe wildcard
```

探针仅使用本机临时 socket，未创建容器或服务。没有更改系统权限、TCC、签名、网络设置或屏幕录制授权；没有请求用户重复授权。真实生产 direct、外部 NAT/防火墙、UI、PAKE 与媒体仍保持 pending，后续应在可控且可达的真实网络 endpoint 上重新验证。

## 2026-12-14 本机复测

旧结果仍保留为其采集时刻的真实观察；本节记录当前状态，不能倒推或改写旧失败。以 Rust 1.100.1、release profile 重跑后，原本机 `signaling::tests::self_hosted_signaling_completes_direct_ice_and_both_data_channels` 在本轮4次实际执行中4次通过。另将 `direct_path_probe` 的输出限于脱敏统计，加入 host candidate 地址类别计数以及固定 channel failure 分类，避免输出私有地址、SDP或错误源文本；探针新增2项分类测试通过。

更新后的 wildcard 对照7次连续通过：双方各有2个 host candidate，全部是 literal-IP 类型、没有 `.local` mDNS 候选；双方 selected path 都是 Direct，合成 control echo 成功。诊断代码更新前曾有一次新的 wildcard `finish_offer` 失败，运行约31.4秒；该次使用的旧探针只记录固定 `finish_offer_failed` 阶段，没有故障细分类，因此不能事后认定为channel-open超时。之后7次 instrumented 运行未重现。非loopback同机 UDP socket 对照也从先前记录的 receive timeout 转为本轮 bind 与 self-receive 均成功。异常的根因、是否由当时接口状态变化引起仍未知；本轮没有调整 TCC、签名、防火墙、路由或网络配置。

当前绑定的 probe/peer/signaling/Cargo.lock 与 binary SHA、每次 wildcard 结果、系统与工具链范围见[2026-12-14 JSON 复验](local-direct-path-recheck-2026-12-14.json)。这些结果支持“当前这台 Mac 上本地候选路径可工作且最近样本连续成功”，不证明两个物理 peer、外部 NAT/公网 ICE、生产 UI path label、屏幕媒体或性能。生产 direct/relay tasks 仍须外部 endpoint 证据。
