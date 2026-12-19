# 2026-12-13 发布产物身份检查补记

本记录验证当前本机产物和可读取的远程历史资产。当前工作树基线为 `abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`，包含未提交改动；没有把 GitHub 上其他分支的成功构建绑定为此工作树的 CI。

## 当前本机产物

| 平台和产物 | 直接检查结果 | 限制 |
|---|---|---|
| macOS 0.5.0 arm64 `ScreenBridge.app` | [结构化报告](current-macos-desktop-artifact-identity-2026-12-13.json)检查 bundle ID `io.github.kingsword09.screenbridge`、版本/build、arm64 Mach-O 和 codesign strict。App executable SHA-256 为 `9b3f02a27013796e8427d95c442305baad22a8f1d5d60830e44567be10ed3411`，签名状态是 ad-hoc。 | 不是 Developer ID 签名或 notarized app；未检查既有安装升级行为。 |
| macOS 0.5.0 arm64 PKG | 同一报告展开本机 `screenbridge-macos-arm64.pkg` 并核对 PackageInfo、`/Applications` 安装位置、嵌入 App 的 bundle/version/arm64/code signature，嵌入 executable 哈希与当前 App 相同。PKG SHA-256 为 `58020c116563945d871f230252bd92902ab35530892e5c5c5c5371669434ec14`，包签名状态 unsigned。 | 未安装 PKG；未验证升级配置保留或生产签名。 |
| Android controller/agent Debug APK 与 iOS unsigned IPA | [结构化移动身份报告](current-mobile-artifact-identity-2026-12-13.json)通过。Controller SHA-256 `8b9681d3a981982a1a3ab892af8354bef56e3ef5d017d21dee5d73c960c8e613`，Agent `baa87a60c85504f53fe38fc832479af414082a0a2ee2ece46d252080a29ae719`，IPA `502ab689cf57114f3b916638088426b2d44eff22cf760d85789feded60d9a14e`。Android 两包都是结构有效的 Debug 签名；IPA App/Extension 均 unsigned。 | 本机没有 release keystore 配置或环境路径，因此 Android release signer lineage 未实测；两 APK 不满足当前固定 release certificate SHA-256 `46255d7b22b35ccb176906c44e5dccb139fc4c6af003326b192e2028a642189a`。iOS 无 Development profile/设备安装。 |
| Windows 当前 ScreenBridge EXE/setup | 本机没有当前 Windows EXE 或安装包。新的 CI PowerShell 元数据采集器、x64 应用/NSIS x86 启动器架构检查和版本字段检查已接入 workflow，fixture 覆盖正确值与错误值。 | Windows SDK/runner 与当前工作树的实际产物检查尚未运行。当前产品 Windows PE 构建证据和签名状态未检查。 |

## 远程构建资产边界

GitHub Actions run [49089358544](https://github.com/kingsword09/screen-bridge/actions/runs/49089358544) 在 2026-12-13 完成 macOS arm64、macOS Intel、Windows 与 PR 来源 Android job。它使用 PR 分支 `codex/tailscale-connectivity`，head `a45462fca6fc8d3c459c96a41f6a259d260300d50550bec94c74ac82ab22e063`，早于当前本地改动。Mac arm64 旧 CI PKG 为 0.5.0，直接检查 package identity、payload App、arm64 与版本通过；PKG unsigned，内嵌 App ad-hoc。该报告不替代上表当前本机 PKG。

同一 Windows PR artifact 的 x86 NSIS 自解压启动器成功包含 x64 应用，但其内部文件名为 `uulan.exe`，不是当前 ScreenBridge 目标名 `screenbridge.exe`。该包来自尚未包含完整改名的分支，不能作为当前 ScreenBridge Windows 安装身份验收。Windows workflow 的历史构建成功也不表示当前新增检查步骤在 Windows runner 上已执行。

可下载的 2026-12-10 nightly Windows 包 SHA-256 与 GitHub Release API 摘要及其 `SHA256SUMS-desktop` 一致。只读展开同样找到 `uulan.exe`，详见[历史资产 JSON](historical-nightly-desktop-artifacts-2026-12-13.json)。它与当前包名不符，状态保留为历史 legacy asset。

## 本机签名执行复核

后续只读枚举发现登录钥匙串中有一个有效的 Developer ID Application 身份，但这不能证明当前非交互打包上下文能够调用对应私钥。实际运行 `tools/package-mac.sh --no-build` 时，候选包签名在 `codesign` 返回 `errSecInternalComponent` 后停止；没有覆盖现有 `dist/ScreenBridge.app`、没有生成新 PKG、没有改钥匙串访问控制，也没有安装或公证。原 App 仍为 ad-hoc（executable SHA-256 `9b3f02a27013796e8427d95c442305baad22a8f1d5d60830e44567be10ed3411`），原 PKG 未变且 unsigned；尚需在可正常使用发布私钥的签名环境验证。当前没有 Developer ID Installer 身份证据，PKG 签名仍待处理。

## 状态

新增工具和样例将 Windows PE 架构、setup 版本资源、应用/安装包签名状态分开输出；Windows release certificate SHA-256 仅从 Authenticode API 的 signer certificate 公共字节计算。当前 fixture/source 测试和本机 macOS App/PKG 检查通过。production 4.2 保持 pending，直至 Windows CI 检查在当前 ScreenBridge 源码上通过，Android 正式签名 APK 匹配固定 release signer，且 signed iOS/平台安装升级门槛有相应证据。
