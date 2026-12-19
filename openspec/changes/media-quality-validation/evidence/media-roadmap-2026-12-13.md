# 2026-12-13 媒体质量与本机回归快照

记录时间：2026-12-13T04:53:27Z 起。源码基线 `abc37f2123c6`，工作树含未提交改动；本记录不是 release candidate、CI run 或干净提交构建证明。

## 媒体结果与适用范围

| 场景 | 结果 | 可以证明 | 仍未证明 |
|---|---|---|---|
| HUAWEI BKL-AL20/API29 Agent → Mac14,3 原生 viewer，LAN Wi-Fi | partial；详见[产物绑定 JSON](../../mobile-controlled-host-assessment/android-final-agent-artifact-observation-2026-12-13.json)。目标 H.264 800×1600@30、4 Mbit/s；180.802 秒、178 个 viewer 样本、656 帧提交到 AVSampleBufferDisplayLayer、解码失败0。Agent CPU 按8核归一化3.7707%，PSS 87,747→94,945 KiB；AC供电下电量100%、电池温度30→31°C。 | 指定 Android 真机与 Mac 的 LAN 收流、解码及显示层提交；该历史实测只绑定 Agent SHA-256 `3aa7cd1cefdada561f03b8aeccec2aa4d856cfc2e14b124c1d3e065ca02662d4`。当前重建 Agent APK SHA-256 为 `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`，尚未重新安装或取得新观测，不能继承旧结果。 | 内容主要为设置页、约每15秒滚动；不证明持续30fps、物理屏幕扫描呈现、屏幕到屏幕延迟、功耗或热稳定。该设备结果不代表桌面4K/高刷验收。历史运行结束时 `MediaProjection=null`、两端进程退出、临时配置清理完成。 |
| Mac14,3 / Apple M2 本机3840×2160@60 HEVC loopback | skipped/历史 partial；本轮[新fresh-run报告](../samples/mac-selftest-2026-12-13-no-authorized-bundle.json)为 skipped。旧同机样本曾记录局部HEVC/首帧/区间延迟，但整套检查未通过，不能作为pass。 | 本轮报告注明授权bundle路径缺失；遥测freshness过滤生效，没有读旧self-test telemetry。 | 不是两台设备间的真实4K验收。已获准路径`/Applications/ScreenBridge.app`当前缺失；`tools/selftest-mac.sh`默认不回退到ad-hoc工作树bundle，SelfTest缺授权时只预检并跳过、不自动请求授权。本轮没有运行媒体路径。有效4K@60跨设备结果、稳定60fps、物理呈现、资源/功耗及热状态均未测。 |
| Mac14,3 / M2 本机3840×2160@60 离屏 VideoToolbox | partial；见[4K@60 H.264/HEVC记录](m2-codec-offline-4k60-2026-12-13.md)。一轮120帧合成YUV420P，实际payload约40.83/40.62 Mbit/s；H.264/HEVC离屏编码吞吐36.09/30.30 frames/s，要求禁止software fallback；编码包与解码帧各120。 | 当前本机VideoToolbox路径在合成输入下完成4K@60 profile编码/解码操作，结果绑定Mac14,3/M2、FFmpeg8.1.1和dirty工作树。 | 不是ScreenBridge host/viewer或真实屏幕流；单轮包含进程与I/O，不是实时FPS/逐帧延迟，也未测4K解码器纯吞吐、网络、显示呈现、GPU、功耗或热稳定。真实桌面4K@60任务2.1仍pending。 |
| 1440p@120/144、1080p@144 | pending | 本轮只读硬件盘点发现外接 DELL U2520DR 面板像素3840×2160、当前 macOS 活动缩放模式1920×1080@60Hz。 | 未核验显示器完整可选模式，也无高刷 host/viewer 会话、网络和实际FPS证据；不把当前60Hz模式泛化为设备能力上限，仍不标为unsupported。 |
| H.264 / HEVC / AV1 codec 离屏对照 | partial；见[720p30三轮对照](m2-codec-offline-2026-12-13.md)和[4K@60 H.264/HEVC单轮检查](m2-codec-offline-4k60-2026-12-13.md)。前者AV1走SVT4.1软件路径；后者只跑VideoToolbox硬件H.264/HEVC。 | 报告分别限定到合成帧 profile；当前结果可用于本机codec instrumentation边界，不外推到产品会话。 | 不是ScreenBridge host-to-viewer、实时端到端延迟、移动/Windows兼容、物理4K/高刷显示、GPU、功耗或持续热测量；AV1目标设备同条件对照仍未执行，AV1不加入运行时。 |
| ProRes | 当前通用交互式远控 no-go；重开门槛见[决策记录](../prores-interactive-decision-v1.md)。 | 已记录带宽、平台覆盖和分发成本不足以支持通用采纳。 | 不声称已进行本项目ProRes端到端实测，也不加入运行时或依赖。 |

桌面设备清单仍以[设备矩阵](../device-matrix-v1.md)为准。当前有可用Mac M2与4K@60显示器记录，但没有合格的桌面跨设备4K验收；Windows目标、高刷新显示器和连续30分钟高负载组合没有本轮设备证据。真实Windows兼容 endpoint、跨网络公网路径和高刷硬件仍须按各自OpenSpec门槛取得。

## 2026-12-14 回归补记

Android标准构建脚本现强制 strict dependency verification，FFI构建使用CI对应的stable Rust toolchain。双ABI FFI、controller/agent Debug单测与APK组装、manifest权限隔离检查成功；APK中的两个ABI native library hash与本地编译文件匹配。Debug及unsigned Release APK的内容清单记录每个包内文件哈希，所有8个native库通过ELF/PT_LOAD和ZIP数据偏移16 KiB对齐；4个独立native库字节均精确映射至Rust target source graph或Gradle runtime AAR。Release assembly也在 strict verification + offline 模式下成功（187 Gradle tasks，2 executed、185 up-to-date）；本机 tools 全套136项、connectivity53项、OpenSpec strict10项及 `git diff --check` 通过。Gradle单测/assembly任务本轮为up-to-date。该补记只说明构建/脚本回归，未产生4K@60跨设备、高刷新、codec设备对照或持续热稳定数据；媒体真实设备验收状态不变。

## 本机实现回归

以下结果来自本机工作树，不能替代公开CI，也不应与真实设备数据混为一列：

| 检查 | 结果 | 证据边界 |
|---|---|---|
| Rust workspace release tests | `cargo +1.100.1 test --workspace --release --locked --offline`：client 24、core 123、internet-transport 9、mobile-ffi 16、RDP connector 40、signaling 10、UI 20，共242项通过；UI另有1项既有 live-update 测试 ignored。 | 包含本地/loopback协议测试与fake connector，不代表本机外网direct路径或Windows/Apple endpoint已通过。 |
| Android | `tools/build-android.sh` 通过：Rust FFI双ABI、controller/agent单测、Debug APK assembly及MediaProjection权限隔离检查。当前 controller SHA-256 `8b9681d3a981982a1a3ab892af8354bef56e3ef5d017d21dee5d73c960c8e613`，Agent SHA-256 `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`；只读身份检查见[最新产物报告](../../production-deployment-and-delivery-acceptance/evidence/mobile-artifact-identity-2026-12-13-current.json)。 | Debug产物与设置中的签名检查不是正式release签名或升级验收。旧 Agent 哈希 `3aa7cd1cefdada561f03b8aeccec2aa4d856cfc2e14b124c1d3e065ca02662d4` 已有上述真机LAN观测；当前APK尚未重新安装。 |
| iOS | `tools/build-ios.sh` 成功：device/Simulator FFI与Xcode Simulator App/Extension build；`tools/package-ios-ipa.sh` 生成0.1.0/build100 unsigned IPA，当前SHA-256 `502ab689cf57114f3b916638088426b2d44eff22cf760d85789feded60d9a14e`。只读metadata/signature检查见[最新产物报告](../../production-deployment-and-delivery-acceptance/evidence/mobile-artifact-identity-2026-12-13-current.json)；270包Rust source inventory collect/verify sidecar已按该IPA哈希重新绑定。 | 编译输出含既有Swift concurrency及unused-result warning；无iOS Development identity/profile，不代表真机ReplayKit或分发。 |
| macOS client | `cargo +1.100.1 build --release -p screenbridge --locked --offline` 成功；当前 `target/release/screenbridge` arm64 executable SHA-256 为 `cd93ee7c487ba9a41579563bb4f37ccb18e6510c8047a2793b559d8ab221dadd`，622包Rust source inventory已绑定该哈希并复验。 | 历史180.802秒真机LAN运行使用viewer `cb07354c…69433c67`，不是当前`cd93ee…`字节；当前构建仅为本机编译。它不代表已授权bundle身份、Developer ID发行包或新的媒体自测。 |
| Mac self-test permission gate | skipped，exit 2 | 本轮`tools/selftest-mac.sh 2`默认检查既定授权路径`/Applications/ScreenBridge.app`，发现bundle缺失后在启动任何程序前退出；源码已移除自动`CGRequestScreenCaptureAccess()`调用。GitHub Actions单独显式指定本次CI创建的`dist/ScreenBridge.app`。 | 本轮没有捕获屏幕、没有完成self-test媒体路径；真实自测仍需要有效且已授权的app bundle。 |
| 本地媒体/connector fixtures | `tools/test-ios-broadcast.sh`：42 checks；`tools/test-connector-viewer.sh`：67项合成CALayer/CGImage checks；workspace还通过client viewer 24项测试。 | synthetic pixels、fixture host或fake connector，不报告为ReplayKit、物理屏幕呈现或真实RDP/Apple endpoint。 |
| 发布身份/文档 | `tools/release_identity.py --pretty` 返回 `configuration_valid`，范围 `source_configuration_only`；当前工作树 Python tools 全套114项、connectivity最新53项、OpenSpec strict 10项及 `git diff --check` 通过。 | identity检查不验证release signing、实际Windows installer或iOS provisioning。当前dirty worktree没有绑定上述结果的CI run；OpenSpec strict只验证规格工件。 |

本轮 workspace internet-transport中9项本地测试全通过；此前[direct-path局部诊断](../../production-deployment-and-delivery-acceptance/evidence/local-direct-path-diagnostic-2026-12-13.md)与[LAN UDP诊断](../../production-deployment-and-delivery-acceptance/evidence/local-lan-udp-path-diagnostic-2026-12-13.md)仍记录真实本机/设备路径受限，不能以本地测试结果覆盖。公开Android/iOS CI run也对应更早提交；当前源码未提交，尚无当前HEAD/dirty diff的CI证明。

## OpenSpec 状态

- 2.1/2.2/2.3：保持 pending。无满足条件的桌面4K/高刷新真实设备记录或30分钟持续矩阵。
- 2.4：保持 pending。现有报告解析/benchmark回归和Mac/移动构建已通过；Mac self-test已改为无授权时不主动请求。已授权bundle路径当前缺失，因此没有运行self-test媒体路径，也没有覆盖所需桌面设备的真实媒体报告。
- 3.2：保持 pending。M2离屏codec报告是partial，尚无兼容真机host/viewer的同内容、同网络AV1对照。
- 4.1：本快照与README已明确列出可验证的真实Android结果、桌面4K/高刷的实测缺项、平台边界及AV1/ProRes结论；未将loopback、离屏codec、fixture或CI包装成设备验收。

完整设备测量仍按[统一测量方法](../measurement-methods-v1.md)与schema记录；不可观测字段继续标成`unmeasured`。
