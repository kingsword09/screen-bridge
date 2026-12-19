# Rust 源码依赖清单实际采集记录

## Scope

2026-12-13，基线829ea1a加未提交工作树。工具逐个target执行locked/offline Cargo metadata；此前批次使用Rust1.100.1，本轮最终Android按实际构建使用Rust1.97.1，其余使用1.100.1，从指定root遍历normal/build边并排除dev-only依赖；生成SPDX2.3 JSON和scope sidecar，随后以相同外部预期执行verify。commit/tag仅工作树基线标签，不证明构建可重现或产物来自干净commit。

开始时离线采集缺少与workspace target解析相关的缓存；显式cargo fetch --locked补齐缓存后重试，Cargo.lock SHA256保持不变。raw metadata及Cargo stderr未写入报告。

## Observations

| 关联对象 | target | Cargo root | 包数量 | 产物绑定 | 生成/复验 |
|---|---|---|---:|---|---|
| android-agent-arm64-rust-sources | aarch64-linux-android | screenbridge-mobile-ffi | 278 | SHA-256已绑定 | pass / integrity_verified |
| android-agent-x64-rust-sources | x86_64-linux-android | screenbridge-mobile-ffi | 278 | SHA-256已绑定 | pass / integrity_verified |
| android-controller-arm64-rust-sources | aarch64-linux-android | screenbridge-mobile-ffi | 278 | SHA-256已绑定 | pass / integrity_verified |
| android-controller-x64-rust-sources | x86_64-linux-android | screenbridge-mobile-ffi | 278 | SHA-256已绑定 | pass / integrity_verified |
| desktop-macos-rust-sources | aarch64-apple-darwin | screenbridge | 622 | SHA-256已绑定 | pass / integrity_verified |
| desktop-windows-rust-sources | x86_64-pc-windows-msvc | screenbridge | 614 | 无Windows产物，未绑定 | pass / integrity_verified |
| ios-device-rust-sources | aarch64-apple-ios | screenbridge-mobile-ffi | 270 | SHA-256已绑定 | pass / integrity_verified |

初次采集时Cargo.lock SHA256：bb80053a5e4dff643f9c49b4778ab26018b6a8fe70c1e988195e337381facba6；本轮最终重新采集使用下文更新的lockhash。全部清单的采集证据为tool_collected；当前解析到的许可证标识均能识别，状态仍为declarations_only_not_approved，不能据此声明许可已审阅。

七组SPDX/sidecar目前保存在本地dist目录，未加入Git，不是已发布release资产。输出示例名称ios-device-rust-sources.spdx.json和ios-device-rust-sources.scope.json；每份sidecar包含root/target、metadata/SPDX/lockfile哈希和可选artifact哈希。正式候选冻结与重建后必须重新生成、复验。

## Android UI 更新后的重新绑定

状态文案修复后controller/agent各50项单测与双APK重新构建。四组Android source inventory以相同locked/offline target metadata重新采集并verify，root仍为screenbridge-mobile-ffi、每图278包；artifact绑定更新为controller SHA-256 6d597b3f9c697e02d1a7ae95e3d501d0226fb6a5327687a5ddb7bc66806b5004、Agent fbc01c120fcea61bdd2b07475264a2245dc2c224070138625cb765269ae3caf3。该重新绑定不提升binary_composition_verified或partial范围；新的Agent短时设备运行证据见 [更新包复测](../../mobile-controlled-host-assessment/android-ui-recheck-2026-12-13.md)。

## Connector 与 iOS 恢复修复后的最终采集

RDP明确TLS配置增加已解析的直接依赖与dev rcgen测试边，Cargo.lock包版本没有因此升级；最终锁文件SHA-256为c7b0794730e8457c41916e6cb9ba0f7d20d11d7df80cbfd2c9190d8e07a8c897。七组清单全部重新执行locked/offline target metadata生成与verify，包数仍为上表数值，生成/复验通过。macOS绑定更新为aa480860f88e518cd18fee40aa65fbbfb02ce18ce4cf812a41087807d14eb3ba，iOS更新为f1b95e5144e23a0856d7703e9aa710fe336d6f29bb253186da7101da3b12792c；Android保持上文最终APK。Windows没有产物绑定。本图root为desktop/mobile-ffi，不能据此声称单独RDP PoC已包含在desktop binary；RDP依赖许可图另行检查，许可批准/二进制组成均仍未验收。

## relay-only 运行时修复后的当前采集

本轮仅relay-only显式禁用可选mDNS，同时加入实际selected-pair/SDP类型计数证据；rtc-ice成为直接运行依赖，包版本未升级。完整workspace release check通过。Mac executable、Android两ABI FFI与双Debug APK、iOS device/simulator FFI与Simulator/unsignedIPA均已重建。Android使用已安装targets的stable Rust1.97.1；Mac/iOS使用1.100.1。首次指定1.100.1的Android构建因该toolchain缺Android target失败，随后按既有stable工具链完成，不将初次失败写为通过。

全部七组重新执行locked/offline/filter-platform metadata并verify通过，包数量仍为上表622/614/270/278。Android collection标记rustup-1.97.1，其他标记rustup-1.100.1；非调用者声明的离线raw metadata。当前Cargo.lock SHA-256为97fa1f7c2abc22d51286c2061e75611fb67bbd6c655619eecedc4d2e199fa91f。

| 当前关联产物 | SHA-256 |
|---|---|
| Mac arm64 executable | a80cde64725ef2a6a3099340a6108a22bdfe704753f6628e76e84323ed4149a6 |
| Android controller Debug APK | 71c718fe8c89a78196af9e0c9535a3873c714f2961266e81e85cdec0c11ebc96 |
| Android Agent Debug APK | 2627b099e66ea46737730bbe9f2c65e3e51cfc71f14c8248dcf48d41c21a04c3 |
| iOS unsigned IPA | ebd876010e13dc552a93e9fb39fc451140dc53242cd5d5981fcd7505a8f27fcb |
| Windows source graph | 无实际产物，artifact_sha256=null |

当前移动产物再次由inspect_mobile_artifacts只读验证身份/版本与本地Debug签名或两个Mach-O未签名状态。最终Agent SHA-256 3aa7cd1cefdada561f03b8aeccec2aa4d856cfc2e14b124c1d3e065ca02662d4与[已安装的180.802秒设备观测](../../mobile-controlled-host-assessment/android-final-agent-artifact-observation-2026-12-13.json)绑定相同字节；本轮重建后仍为同一哈希，没有重新安装或录屏授权。其他设备测试仍分别绑定其自身的99784/fbc0等历史哈希，不可互换。真实coturn证据单独绑定LinuxELF，亦不替代设备产物验收。direct通配接口测试仍有本机失败诊断；清单生成/复验不证明网络通过。

## 兼容 viewer 与本地配置写入安全改进后的重建

本轮在上一节relay-only runtime修复后又新增默认fail-closed DesktopConnector产品验收钩子、共享有界viewer pump、独立Mac AppKit和Windows GDI候选raw viewer，以及Unix配置JSON安全原子写入；无新Cargo依赖，Cargo.lock SHA保持97fa1f7c2abc22d51286c2061e75611fb67bbd6c655619eecedc4d2e199fa91f。完整Mac workspace release all-targets check、core122、RDP40、Mac候选runner24、Android两个flavor各50、tools89、connectivity51、OpenSpec strict9均通过。Windows core test profile typecheck通过；Windows workspace cross-target仍因本机ring C编译缺MSVC assert.h失败，未声称Windows候选viewer端到端编译成功。

随后按最终源码重建并重新collect/verify七组inventory，resolved package数不变：
| 当前产物 | SHA-256 |
|---|---|
| Mac arm64 release executable | cb07354c748342a57e2fcec630b4d09db1121a71c07b52e67e93966a69433c67 |
| Android controller Debug APK | a26c787ab3b23ef5110eaa8b79361ac9ac8f6556c6602490c6c3cb336c0811b9 |
| Android Agent Debug APK | 3aa7cd1cefdada561f03b8aeccec2aa4d856cfc2e14b124c1d3e065ca02662d4 |
| iOS unsigned IPA | 82b7896fadecbe30b30496a8acebd939ae8fb99278463ef156f67a955a78253b |
| Windows source graph | no artifact, artifact_sha256=null |

Rust targets/toolchains unchanged: Android actual Rust1.97.1; Mac/iOS1.100.1.七组sidecar逐一核对lock hash和各实际可用产物hash；partial及非binary composition verified状态保留。此前661帧测试绑定Agent fbc01c12与Mac cc53bafc；最终3aa Agent / cb07 Mac字节另有656帧、178样本的精确哈希真机记录，见移动change的final artifact observation；两组证据分别保留，不能互换。iOS unsigned IPA哈希曾为82b789，后续be664重打包另行重绑，见本文末尾follow-up。最新静态身份检查见 [移动产物JSON](mobile-artifact-identity-2026-12-13.json) 及 [follow-up JSON](mobile-artifact-identity-2026-12-13-followup.json)。本地配置写入测试仅证明合成fixture文件权限/失败边界，不读取或迁移真实配置，也不等同OS ACL/备份安全审阅。

## Limitations

该图是resolved Rust source dependency inventory，binary_composition_verified=false、partial=true。Cargo workspace feature统一可能过近似；build/proc-macro标为host编译域，不声称所有package均在安装包内。registry checksum标识源码crate，不是二进制。

未覆盖Gradle传递JAR/AAR、Apple SDK和系统/Swift运行时、Windows SDK/DLL/driver、构建脚本下载及容器镜像。Android每个APK的两个ABI分别采集，但不代表APK完整依赖清单。iOS App/Extension共享同一device FFI图，不把Simulator图计为device图。Windows图没有实际EXE/installer绑定。

清单与sidecar未签名；hash只能对可信外部预期检查完整性，不能自行证明来源。未知许可证策略、许可证全文/notice、漏洞检查、完整产物SBOM与独立安全审阅仍需执行，task5.2保持未完成。

工具、复跑与边界见 [依赖清单说明](../../../../docs/dependency-inventory.md)。

TURN username随机opaque id签发变更只影响真实signaling二进制行为与内部relay探针；Cargo依赖和manifest解析图不变。该服务端代码更新本身不等同于之前已绑定的桌面/移动app产物发生变化；真实 coturn 与密钥轮换需要以新的signaling/probe ELF单独复验。

## 2026-12-13 unsigned IPA 重打包跟进

本轮`tools/package-ios-ipa.sh`重建IPA后，SHA-256变为`be6643c46e8363550fec4fc2b3d57dddd1681a2933b60181217e526ca833ef2e`（0.1.0/build100 unsigned）；此前82b789...记录保留其历史文件绑定。使用Rust1.100.1、同一Cargo.lock（SHA-256 `97fa1f7c2abc22d51286c2061e75611fb67bbd6c655619eecedc4d2e199fa91f`）对`screenbridge-mobile-ffi`/`aarch64-apple-ios`重新locked/offline collect+verify：270个解析包，报告与scope绑定新IPA SHA，验证`integrity_verified`。本地follow-up的commit字段只指HEAD `abc37f2123c6`，工作树仍dirty；SPDX图是partial Rust source inventory，`binary_composition_verified=false`，未覆盖Swift/系统依赖，也不是许可批准或代码签名证明。sidecar在本机`dist/`，没有加入Git。

## 2026-12-13 后续 IPA 身份与清单刷新

再次核对当前`dist/screenbridge-ios-0.1.0-unsigned.ipa`后，实际大小为3,568,744 bytes、SHA-256为`502ab689cf57114f3b916638088426b2d44eff22cf760d85789feded60d9a14e`。`tools/inspect_mobile_artifacts.py`对当前 controller/agent Debug APK 和 unsigned IPA 的只读检查均通过；APK哈希分别为`8b9681d3a981982a1a3ab892af8354bef56e3ef5d017d21dee5d73c960c8e613`和`baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`。报告保留Debug签名、IPA无签名/无provisioning profile，以及正式签名血缘、真机安装升级和ReplayKit验收`not_checked`状态，见[最新产物身份JSON](mobile-artifact-identity-2026-12-13-current.json)。

用Rust1.100.1、`screenbridge-mobile-ffi`、`aarch64-apple-ios`、Cargo.lock SHA-256 `97fa1f7c2abc22d51286c2061e75611fb67bbd6c655619eecedc4d2e199fa91f`及基线HEAD `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`再次执行`--locked --offline` metadata collect：270个解析包；SPDX与scope绑定当前IPA SHA，随后verify返回`integrity_verified`。文件[SPDX](ios-device-rust-sources-2026-12-13.spdx.json)与[scope sidecar](ios-device-rust-sources-2026-12-13.scope.json)保存在本evidence目录。HEAD只是dirty工作树基线；清单仍为partial Rust source graph、`binary_composition_verified=false`，不覆盖Swift/Apple SDK、Gradle/系统依赖、最终二进制组成、许可批准或独立安全审阅。

同轮还为当前`target/release/screenbridge`（arm64，SHA-256 `cd93ee7c487ba9a41579563bb4f37ccb18e6510c8047a2793b559d8ab221dadd`）以Rust1.100.1、`screenbridge`/`aarch64-apple-darwin` target重新执行locked/offline collect+verify：622个解析包，`integrity_verified`。SPDX与scope分别见[macOS清单](macos-desktop-rust-sources-2026-12-13.spdx.json)及[sidecar](macos-desktop-rust-sources-2026-12-13.scope.json)。清单标签是`working-tree-macos-0.5.0`，iOS清单标签是`working-tree-ios-0.1.0`，仅为本地版本/产物标签，不是发行tag；两份sidecar均关联dirty HEAD `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`。Mac/iOS清单都仅覆盖解析的Rust normal/build依赖，不验证最终app/package组成、发行签名或独立安全审阅。

## 2026-12-13 Mac self-test no-prompt build

为避免权限状态错误时重复弹出系统授权，本轮从`SelfTest.swift`缺授权分支移除了`CGRequestScreenCaptureAccess()`，保留`CGPreflightScreenCaptureAccess()`并直接返回skipped；源码确认self-test不再请求Screen Recording权限。`cargo +1.100.1 build --release -p screenbridge --locked --offline`通过，当前arm64 executable SHA-256 `f38dadf5bd712589b3de15b1da31aaeb608bc91342982fe538394f10b5477770`。原Mac source inventory绑定的cb07 binary因源码字节变化不再代表当前executable，故本地`dist/macos-rust-sources.spdx.json`及scope已重新collect+verify：Rust1.100.1、`screenbridge`/`aarch64-apple-darwin`、622个包、新binary hash。当前`/Applications/ScreenBridge.app`缺失，唯一workspace bundle为ad-hoc签名；没有运行self-test或捕获屏幕，因此该构建仍无媒体路径结果。inventory仅是partial Rust source graph、`binary_composition_verified=false`，不是发行签名、许可批准或设备验证；sidecar留在本机`dist/`。
