# 跨平台身份配置审计复验

记录时间：2026-12-14T18:56Z（上海时间 2026-12-15 02:56）  
源码 HEAD：`abc37f2123c60a301ca1d479983274e38f1794bd7cab720b2d972ce7ffeccd9f`；工作树含未提交改动。  
运行环境：macOS，`rustc 1.102.0-nightly (fb83c26bd 2026-12-12)`。

## 本机结果

- `python3 -m unittest discover -s tools -p 'test_release_identity.py' -v`：15 项 source/fixture 测试通过。
- `python3 tools/release_identity.py --pretty`：`configuration_valid=true`。检查覆盖 Android controller/agent 身份与签名指纹配置、macOS bundle/pkg 配置、Windows installer/SCM/注册表身份配置，以及 iOS app/extension 身份、版本与 unsigned 分发提示。
- 报告范围为 `source_configuration_only`；工具明确将实际 release signer、安装包/IPA 身份和已安装升级行为列为 `not_checked`。

## 验收边界

本次没有签名、安装或启动任何产物，也没有测试升级。配置中固定 Android release signer 指纹不证明当前 APK 由该证书签出。当前 ScreenBridge Windows EXE/setup 的实际元数据、Android 正式 release signer、iOS provisioning，以及受支持旧版到候选版的安装升级仍未验证；此前本机 Debug/unsigned 产物检查不能代替这些条件。因此 OpenSpec 4.2 保持 pending，4.3 仍须真实受控设备/VM。
