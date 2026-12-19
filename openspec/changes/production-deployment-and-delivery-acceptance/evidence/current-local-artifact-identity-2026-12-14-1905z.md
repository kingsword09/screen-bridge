# 当前本地产物身份只读复核

记录时间：2026-12-14T19:05Z（上海时间 2026-12-15 03:05）  
源码 HEAD：`abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`；工作树含未提交改动。  
运行环境：macOS。本报告仅检查本机已有文件，没有安装、启动、签名或修改产物。

## 当前产物结果

- macOS App/PKG：`inspect_desktop_artifacts.py` 返回 `artifacts_valid=true`。App `io.github.kingsword09.screenbridge`、版本 `0.5.0`、arm64；App 签名为 ad-hoc。PKG 版本与 payload 一致，ID 为 `io.github.kingsword09.screenbridge.pkg`，安装位置 `/Applications`，签名为 unsigned。App executable SHA-256：`9b3f02a27013796e8427d95c442305baad22a8f1d5d60830e44567be10ed3411`；PKG SHA-256：`58020c116563945d871f230252bd92902ab35530892e5c5c5c5371669434ec14`。
- Android Debug controller/agent：applicationId 分别为 `io.github.kingsword09.screenbridge` 和 `.agent`，版本 `0.1.0`/`0.1.0-agent`、build 100；签名结构验证通过，但 signer 仅属于 Debug artifact。SHA-256 分别为 `423e821531644dfc029bcf0ace7afd34c2537dc9469eb53fa1a765fbfc669fb4` 和 `4e20f2a21da694d692200227260c96639617805b351b8051c5789c42a189aec9`。
- Android Release controller/agent unsigned APK：检查器在签名阶段分别以 `apk_signature_missing` 拒绝，未标为可发布或已签名。文件 SHA-256 分别为 `f8362c42529387320c75d7a4d3ef49dfdb8311c31dd594c1be8c42460de22418` 和 `6c055a8764475e89cff1229ce83e1c0ddc40c47e3299710c3cc2b05f7cd0f05b`。
- iOS IPA：bundle ID `io.github.kingsword09.screenbridge`、ReplayKit extension ID `.broadcast`、版本 `0.1.0`、build `100`；两个 Mach-O 均 unsigned，未包含 provisioning profile。SHA-256：`502ab689cf57114f3b916638088426b2d44eff22cf760d85789feded60d9a14e`。
- 检查器回归：desktop artifact fixtures 10/10、mobile artifact fixtures 17/17、release identity source/fixture 15/15 通过。

## 未验证项

当前 `dist` 没有与 dirty HEAD 绑定的 Windows ScreenBridge EXE/setup。已存在的 nightly setup SHA-256 `35e8a474d56ac23ad480c195d3b4c95e631555cfe0c1b37f1253b20eaae7b4f1` 与 2026-12-10 历史 nightly 记录相同；PR run 49089358544 的 setup 来自旧 head，不能代表当前 ScreenBridge 产物。没有本机 Android release keystore；iOS provisioning/签名、macOS Developer ID 发布链、Android release signer lineage 与各平台安装升级行为仍未验证。

这些只读构建产物检查不证明旧版到新版升级兼容性、设备运行行为或发布来源可信度。production 4.2、4.3 保持 pending。
