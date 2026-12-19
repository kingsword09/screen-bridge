# ScreenBridge 本机跨平台与直连复验

观察时间：2026-12-14T21:56Z（上海时间 2026-12-15 05:56）。分支 `codex/self-hosted-connectivity`，基线 HEAD `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`；工作树含未提交改动。本记录不代表冻结候选、远端 CI、Windows 原生运行、公网或受控设备会话。

## 本机回归

- 在 internet-transport 与 RDP connector 文件按 workspace toolchain 格式化后，`cargo +1.100.1 test --workspace --release --locked --offline` 最终复验通过 **252 项**，1 项既有 live-update 测试 ignored。分组为 desktop client 29、core 123、internet transport 9、mobile FFI 17、RDP connector 43、signaling 10、UI 21。workspace 第一次运行时直接 ICE signaling 测试在非 loopback 候选上超时；经下述拆分后，全套复验通过。
- `python3 -m unittest discover -s tools -p 'test_*.py' -v`：**168 项通过**；`python3 -m unittest discover -s deploy/connectivity -p 'test_*.py' -v`：**53 项通过**。
- `tools/test-ios-broadcast.sh`：**55 checks 通过**，范围为合成像素、真实 VideoToolbox 编码与 fixture host adapter，不含系统 ReplayKit picker 或设备广播。
- `tools/build-ios.sh --skip-ffi` 以 Xcode 26.2 构建 `ScreenBridgeIOS` Simulator scheme 成功；目标图包含 iOS App、`ScreenBridgeBroadcast.appex` 和共享 Apple core。该构建未签名、未安装或启动模拟器应用。
- `tools/build-android.sh` 的双 ABI mobile-ffi 构建、APK 打包/inventory、native source binding、16 KiB 对齐与 Android runtime inventory 通过；Gradle 首次报告测试 task `UP-TO-DATE`，因此随后显式执行 `./gradlew --offline --dependency-verification=strict --rerun-tasks :app:testControllerDebugUnitTest :app:testAgentDebugUnitTest`。两 flavor 分别 **57/57** 通过，Gradle 汇总为 54 tasks executed。当前 Debug APK SHA-256：controller `9a701fb048b86bfffc3942a048c1acc3869e459b26f3585c051c6ed228bfd9a0`；agent `10b473eb9e143a42fee304438584c940938a5f7e515b63c6d667be93eb27a7c0`。Release signer 与设备升级不在本轮验收范围。
- `openspec validate --all --strict`：10/10 通过；`git diff --check` 通过。

## 本机 ICE 故障隔离

- 失败的全接口 signaling 集成样本暴露两端脱敏传输状态均停在 `ICE=Checking`，`DTLS/SCTP=Connecting`，没有 selected candidate pair。新诊断只输出状态枚举和 selected-pair 布尔值，不输出候选地址、SDP、邀请码或凭据。
- 将同机 invite/signaling/PAKE/control/media 集成测试显式绑定 `127.0.0.1:0`，隔离它要验证的本机信令和加密应用载荷合同；生产 `join_host`/`join_viewer` 仍绑定 `0.0.0.0:0`。wildcard 接口候选与实际 Direct nomination 仍由独立 `direct_path_probe wildcard` 检查。
- 变更后 loopback signaling/PAKE/data-channel 集成单测通过；全 internet-transport 9/9 与 workspace 252 项通过。当前格式化源码重建的 wildcard probe 输出：offer/answer 各 2 个 host candidate（均为 literal-IP 类型、无 mDNS local name），双方 selected path 为 Direct，合成 control echo 成功。probe SHA-256 为 `09789514e2a11d9008fbbee8b65d0aea35167a9f8d89b001e2d5e9a4bd5bbc81`；peer 源 `9ac369d3a00392892417f1cfb0a7fded62fe2f37199f7da91a6f419d97fcfa8f`；signaling 源 `6c1331576d80d1d16ac0cde8d758f4c466603e6cf1da2425dd36d69d879c6279`；RDP诊断测试源 `432f24edcced72e6961e94fa6769ddfd67ddc03faac50931a0c32ed339e23d0e`；Cargo.lock `7cb7027e46b9c7f7e7c66f7101deb54a0decb074d76ccebb737a301aa856a437`。
- 这是同机本地候选路径证据。它不覆盖公网两个网络、外部 NAT/防火墙、真实 TURN-only peer、UI 路径显示或真实媒体，不解除 production task 2.3 的门槛。

## 外部设备与部署门槛

- Xcode 当前列出已配对且 booted 的 iPhone 26.5；Developer Mode enabled，但 Developer Disk Image services unavailable、device tunnel disconnected。本机 Apple Development identity 为 0，provisioning profile 为 0，不能安装/启动 ReplayKit 真机包。本轮没有触发安装、配对确认或系统广播。
- Xiaomi 2107119DC/API 34 仍在线。MediaProjection/`MobileHostService` 未运行，录屏 AppOp 仍为默认 `ignore`；没有请求或批准系统录屏、创建 VirtualDisplay 或连接 viewer。
- Windows Rex runner 仍在 SSH 身份认证处失败；`server-node` 未找到 Rex。当前 GitHub run 列表中最近成功 run 的 head SHA 早于本工作树，不作为当前 dirty HEAD CI。
- 仓库没有 operator `deploy/connectivity/.env`；公网 DNS、证书、公网地址与 TURN secret 未配置。没有部署或访问公网。

因此此复验补足了当前本机 Android/iOS build/test、Rust 回归与本地 ICE 隔离证据；移动实机媒体、iOS ReplayKit、Windows 原生 runner、受控 RDP/Apple endpoint、公网 direct/relay、签名升级和独立安全审阅继续 pending。
