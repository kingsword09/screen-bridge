# Rust 源码依赖清单

工具 [rust_dependency_inventory.py](../tools/rust_dependency_inventory.py) 生成 SPDX 2.3 JSON 和必须配套的 scope sidecar。它记录给定 Cargo root 在给定 target 的已解析 Rust 源码依赖图，提供产物、Cargo.lock 和清单之间的 SHA-256 绑定，供发布与安全审阅复查。

这是一份部分依赖清单，不是经过二进制组成核验的完整发布包 SBOM，也不是许可证批准、漏洞扫描或独立安全审计。production task 5.2 的独立审阅仍需另外完成。

## Scope

- 从指定 root 的 resolve node 遍历 normal/build 边，排除仅 dev 依赖；同一依赖同时含 normal 和 dev 边时保留 normal。不能从整个 workspace 的 package 列表直接推断安装包内容。
- 根据 build 边与 proc-macro target 标记 host 编译域，并传播其子依赖；同一 package 可同时用于 host 与 target。feature 列表是 Cargo resolved metadata 的视图，workspace feature 统一等行为可能比实际构建宽；没有证明经过 LTO 后的实际静态链接集合。
- SPDX package 包含名称、版本、声明许可证、purl 与来源类型。Cargo registry checksum 只标识源码 .crate archive，不是 DLL、静态库或安装包校验和。Git 来源记录锁定 revision 与来源摘要；Git/私有 registry URL 整体省略，避免 URL 路径或 query 泄露凭据。公开 crates.io 下载 URL 可输出。
- 没有声明许可证、自定义 LicenseRef，或不在工具保守 SPDX 标识表内的许可证记为 NOASSERTION，并单独显示 pending；可通过 --deny-unknown-license 阻止生成。识别到许可证表达式不表示许可证已批准使用，完整许可证文本及 notice 仍需审阅。标识表更新须核验 SPDX License List，不能为了变绿把未知许可当 MIT。
- Gradle 传递 JAR/AAR、Apple SDK/系统 framework 与运行时、系统库、Windows driver、构建脚本额外下载和容器镜像包均未覆盖。无远程 SwiftPM package 也不表示 Apple SDK/运行时已完成清单。
- Android release `controllerReleaseRuntimeClasspath` / `agentReleaseRuntimeClasspath` 有独立的 [Gradle runtime inventory](../tools/inventory_android_runtime.py)：通过 Gradle offline 解析器采集实际选中的 AAR/JAR 文件名、大小和 SHA-256，再关联 Maven POM 许可证声明及 POM SHA-256。子 POM 没有许可证时，工具只沿其坐标明确指定的 Maven parent POM 链最多查4层；每层的坐标、哈希和来源单独记录，找不到/解析失败仍保持 pending。当前清单85个组件、170个variant工件的许可证元数据均已解析，`listenablefuture:1.0` 的Apache-2.0来自 `guava-parent:26.0-android`，核对记录见[继承证据](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-listenablefuture-license-inheritance-2026-12-14.json)。这不等于法律批准或二进制来源证明。Android app 启用了 configuration dependency locking，build/release 使用的锁文件与 settings catalog lock 一并保存；Gradle verification metadata 对构建任务解析到的插件/构建/应用 artifact 记录 SHA-256，已用严格校验和离线 build/test/package 复验。初始 checksum baseline 来自当时 Gradle 缓存，不带上游签名证明，也不证明首次入缓存来源。runtime清单不覆盖 Gradle plugin/buildscript、Android SDK/framework、Rust `.so`、CI actions、容器或最终 APK 全部组成。当前清单见 [Android runtime evidence](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-gradle-runtime-dependencies-2026-12-14.json)。
- Android DEX 增加了 [class-name attribution 检查器](../tools/map_android_dex_classes.py)：它核验 runtime inventory 绑定的构建/锁文件输入及Gradle AAR/JAR大小和SHA-256，再按名称匹配 DEX 类、依赖归档类和本项目 Kotlin/Javac 输出；项目匹配保留 classfile SHA-256 与 `SourceFile` basename。当前四个 Debug/unsigned Release flavor 报告见 [2026-12-14 证据说明](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-dex-class-attribution-2026-12-14.md)。这是名称与编译输出调试元数据的归属，不是字节码/源码等价；约4,800–5,600类仍未归属，不能提升为 APK 完整 SBOM。标准 Debug build 和 Release packaging 脚本会生成报告，Release 仍需真实签名器运行后验收。
- CI/workflow action 与 connectivity 镜像引用有单独的 [供应链引用清单](../tools/inventory_ci_supply_chain.py) 和 [2026-12-14 采集报告](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/ci-supply-chain-reference-inventory-2026-12-14.json)：报告绑定3份 workflow、Dockerfile 和 Compose 的源码 SHA，记录26次 action 使用、7个仓库/ref及各自公开 LICENSE 文件哈希，以及4个 build/runtime 镜像引用。当前 workflow action 已固定到 commit SHA，4个镜像也固定到公开 Docker Registry manifest digest；精确采集来源和更新时间见[manifest digest 记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/container-manifest-digests-2026-12-14.md)。许可证文件均未声明可自动识别的 SPDX identifier，故保持 `NOASSERTION`。它是供审阅者定位的引用快照，不是 action 代码/镜像层 SBOM、许可证批准、漏洞扫描或生产 provenance 证明。
- 较早的 [2026-12-14 锁文件扫描](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rustsec-lockfile-audit-2026-12-14.md) 与[机器结果](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rustsec-lockfile-audit-2026-12-14.json)是 IronRDP 0.12 锁图的历史快照：当时 1093 个依赖有1条 RSA vulnerability、10条 unmaintained、9条 unsound。随后 `ironrdp-connector 0.13.0` 发布；最初组合意外解析到 `ironrdp-pdu 0.11.0`，已在独立兼容性尝试中失败。发现 PDU 0.11.1 后，当前 RDP 候选已在 dirty 工作树改为 IronRDP 0.13 组合并选中稳定 `rsa 0.10.0`。新 cargo-audit 报告见[机器结果](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rustsec-lockfile-audit-ironrdp-013-followup-2026-12-14.json)：1099 个依赖，0 vulnerability、10条 unmaintained、9条 unsound，未 suppression；完整验证和限制见[RDP 更新记录](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rdp-ironrdp-013-rsa-fix-validation-2026-12-14.md)。RSA 漏洞已从当前候选 lock graph 消除，但这些结果不验证最终平台二进制组成、真实 RDP endpoint、许可证批准或独立安全审阅，RDP 产品入口仍关闭。
- 2026-12-15 在当前 `Cargo.lock` 上用临时 root 的 cargo-audit 0.23.0 fresh re-scan：1099个依赖、0 vulnerability、10条 unmaintained、9条 unsound、0 yanked、无 suppression；锁文件 SHA 和原始 JSON SHA 与 IronRDP 0.13 验证记录一致。报告见[复扫说明](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/rustsec-lockfile-audit-followup-2026-12-15.md)。这仍是 lockfile findings，不是最终平台二进制 SBOM、独立审阅或风险 disposition。
- sidecar 的产物 SHA-256 仅将这份源码图关联到指定字节，不证明那些 package 均被打包。commit/tag/toolchain 标签由调用者提供，不是签名证明，也未核验工作树清洁。Rust crate 版本与 iOS/Android App 版本可以不同；工具不把 mobile-ffi 版本当 App 版本。

## Usage

需要 Python 3.11+ 标准库，不安装新依赖。运行环境必须已拥有该 target 的 Cargo metadata 所需本地缓存；--collect 固定使用 --locked --offline，不会主动下载或更改 Cargo.lock，也不执行构建。

示例为 iOS device FFI 源码图关联 unsigned IPA；请传入当前实际 commit/tag，而不是把例子当作已发布证明。先确认产物已经构建完成，输入与输出文件路径必须互不覆盖：

~~~sh
python3 tools/rust_dependency_inventory.py generate \
  --collect --cargo-toolchain 1.100.1 --toolchain rustup-1.100.1 \
  --lockfile Cargo.lock --root screenbridge-mobile-ffi \
  --target aarch64-apple-ios --commit CURRENT_COMMIT --tag ios-v0.1.0 \
  --artifact dist/screenbridge-ios-0.1.0-unsigned.ipa \
  --output dist/ios-rust-sources.spdx.json \
  --scope-output dist/ios-rust-sources.scope.json

python3 tools/rust_dependency_inventory.py verify \
  --inventory dist/ios-rust-sources.spdx.json \
  --scope dist/ios-rust-sources.scope.json \
  --lockfile Cargo.lock --root screenbridge-mobile-ffi \
  --target aarch64-apple-ios --commit CURRENT_COMMIT --tag ios-v0.1.0 \
  --artifact dist/screenbridge-ios-0.1.0-unsigned.ipa
~~~

CURRENT_COMMIT 必须替换成实际 7–64 位十六进制 commit。当前工作树有未提交变化时，commit 标签仅标基线；应在审阅记录中明确 dirty 工作树事实，不能将其描述为该 commit 的可重现发布构建。

需要离线处理已采集 JSON 时，将 --collect 换成 --metadata FILE。原始 Cargo metadata 含本地绝对路径，可能还含仓库 URL，应只保存在本地临时目录；工具不把原始内容复制到输出。raw metadata 没有“采集 target”的可信字段，因此离线输入的 target_filter_evidence 明确为 caller_asserted；脚本直接执行受控 --filter-platform 命令时为 tool_collected。verify 能核对 sidecar 与外部期望值，不能独立重建采集历史或把 caller_asserted 提升为真实 target 证明。--toolchain 也是调用者标签，实际 CI 仍应保存可信编译器版本记录。

不关联安装包时可省略 --artifact；sidecar 的 artifact_sha256 为 null，verify 时也必须省略。关联后验证必须再次提供相同产物，不能不传产物而跳过该校验。

## Recommended roots and targets

| 平台产物 | Cargo root | device/runtime target | 额外未覆盖部分 |
|---|---|---|---|
| macOS desktop | screenbridge | aarch64-apple-darwin | Apple SDK、Swift/系统运行时、签名与 PKG |
| Windows desktop | screenbridge | x86_64-pc-windows-msvc | 系统 DLL、SDK、installer/service 与 driver |
| iOS App + Extension | screenbridge-mobile-ffi | aarch64-apple-ios | Swift/Apple SDK、App Group/Keychain entitlement 与 IPA |
| Android controller/agent | screenbridge-mobile-ffi | aarch64-linux-android、x86_64-linux-android 分别记录 | Gradle runtime 传递依赖、Android framework、APK |

iOS App 与 Extension 都链接同一 FFI，可在审阅材料中关联同一 device Rust 清单，但不能把 Simulator 图当作 device IPA 的图。桌面当前 root 没有链接整个 workspace 中的 RDP PoC，不应为显得完整把全部 workspace 包加入 desktop 清单。

### Android Gradle runtime inventory

~~~sh
python3 tools/inventory_android_runtime.py \
  --output openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-gradle-runtime-dependencies-2026-12-13.json
python3 -m unittest discover -s tools -p 'test_inventory_android_runtime.py' -v
~~~

Gradle 本身使用 `--offline`，失败时脚本不打印原始 Gradle 输出或本地路径。缺少的 Maven POM license 元数据可从固定 HTTPS 公共仓库只读查询；报告将此类记录标为 `public_pom_lookup`，绝不宣称其为实际 artifact provenance。用 `--offline-license-metadata` 可禁止查询；没有可验证父POM声明的组件仍保持 pending。清单输出不含 artifact cache 路径、签名密钥、环境值或完整构建日志。2026-12-14复验时Android runtime inventory的12项、APK content inventory的11项、native source mapper的10项fixture/安全测试通过；RFB探针另有6项fixture通过，全套tools测试156项通过。controller/agent Debug单测与APK组装、Release APK组装在 dependency locking 和 `--dependency-verification=strict --offline` 下复验成功（Gradle任务均up-to-date）。这些只验证当前缓存哈希、父POM许可证元数据及本地构建范围，不验证release签名、升级、artifact来源或完整APK SBOM；`verify-signatures=false`，Gradle初始hash baseline也没有可信上游签名。

### CI action and container reference inventory

CI action 和自托管 build/runtime 镜像引用快照可用以下命令复核。`--resolve-upstream-licenses` 只读取每个 workflow 声明 ref 下的公开 LICENSE 文件并记录字节哈希；verify 会检查生成器、workflow、Dockerfile、Compose 的 SHA 及 action/image 引用仍与当前工作树一致；`--require-immutable` 会在任一远程 action 未固定 commit SHA、Docker action 未固定 digest 或镜像未固定 registry digest 时 fail closed。三份 workflow 在 checkout 后均运行该门禁。所有命令均不解析 action 源码传递依赖或容器 image layers。

~~~sh
python3 tools/inventory_ci_supply_chain.py --resolve-upstream-licenses \
  --output openspec/changes/production-deployment-and-delivery-acceptance/evidence/ci-supply-chain-reference-inventory-2026-12-14.json
python3 tools/inventory_ci_supply_chain.py --verify-report \
  openspec/changes/production-deployment-and-delivery-acceptance/evidence/ci-supply-chain-reference-inventory-2026-12-14.json
python3 tools/inventory_ci_supply_chain.py --require-immutable \
  --output /tmp/screenbridge-supply-chain-immutable.json
python3 -m unittest discover -s tools -p 'test_inventory_ci_supply_chain.py' -v
~~~

### Android APK content inventory

`tools/inventory_android_apk.py` records the SHA-256 and size of every regular ZIP member in the controller/agent APKs. For each native library it verifies ABI-directory/ELF-machine agreement, every `PT_LOAD` segment's 16 KiB alignment, and uncompressed ZIP data offset alignment. The standard Debug build and Android release workflow run this check; the report itself explicitly leaves signer verification and source provenance out of scope.

The 2026-12-14 [unsigned Release APK content report](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-release-apk-contents-2026-12-14.json) and [Debug APK report](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-debug-apk-contents-2026-12-14.json) bind every archive member to its containing APK hash. All eight native-library entries across the two variants/ABIs passed both 16 KiB checks. The inventory has 11 focused security/format tests and runs in the standard Debug build and signed Release workflow.

`tools/map_android_apk_native_sources.py` adds exact-hash source matching for packaged native libraries. It verifies the selected Gradle AAR bytes against the runtime inventory before hashing nested `jni/<abi>/*.so` members, and binds the project FFI library to a target-filtered Rust source sidecar whose artifact hash equals the APK member. The [current native source binding report](../openspec/changes/production-deployment-and-delivery-acceptance/evidence/android-native-source-bindings-2026-12-14.json) maps all four distinct native paths/hashes across controller/agent Debug and unsigned Release packages. The mapper has 10 focused security/boundary tests and runs in the standard Debug build and signed Release workflow.

This remains a partial native-only source map. It does not map merged DEX/resources to Gradle coordinates, authenticate the original cache source of an AAR, verify APK signatures, or establish license approval/provenance or a complete product SBOM.

## Verification and release status

verify 重新检查 SPDX 字节哈希、可选产物哈希、Cargo.lock 哈希、root/target/commit/tag、registry 源码 checksum、所有 edge 的包存在性与 root 可达性，并确认 SPDX 图和 sidecar 一致、scope 未被提升为完整二进制清单。输出只包含通用结果；原始 Cargo stderr、输入路径和任意 Git/私有 registry URL 不会进入报告。包名、版本和 feature 名必须通过受限字符校验；这些字段作为依赖身份仍会公开，私有包身份应由发布负责人额外审阅。

清单和 sidecar 均未签名，攻击者若能同时改写它们和外部期望值，纯 hash 无法证明来源。正式发布仍需可信 CI/签名 provenance、全部生态依赖清单、许可证/notice 审阅、漏洞检查及独立安全审阅。工具目前不改发布 workflow，生成成功不会自动触发发布或完成安全门槛。

~~~sh
python3 -m unittest discover -s tools -p 'test_rust_dependency_inventory.py' -v
~~~

测试使用离线 metadata/Cargo.lock fixture，覆盖 target 图差异、dev 排除、host build/proc-macro、同名多版本与来源、缺失 node/checksum、未知许可证、图/产物/lock 篡改、任意路径/URL 凭据脱敏和 CLI 往返。它不能替代每个平台的真实 metadata 采集或二进制构建证据。
