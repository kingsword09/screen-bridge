# 上游来源与许可证

ScreenBridge 当前桌面和移动控制端基线来自 [jizizr/uulan](https://github.com/jizizr/uulan)，快照版本为 `v0.5.0`，上游 commit 为 `90c7ddab94e7b9271d13fcc5283db16c24787641`。

该上游代码按仓库根目录的 MIT License 授权。ScreenBridge 保留了原始 `LICENSE` 文件；后续修改不改变上游作者对原代码的版权归属。项目中 Cargo、Swift Package、Android Gradle 依赖及其他第三方组件仍由各自许可证约束。发布二进制前必须根据实际纳入和分发的依赖生成、检查第三方许可证清单。

上游没有提供一个单独的 `THIRD_PARTY_NOTICES` 文件。因此本文件不声称所有依赖都已获统一再授权，也不替代构建产物的依赖清点。

ScreenBridge 从该快照开始独立演进。首次导入曾保留上游 crate、Swift module、FFI 和协议内部名称，以降低跨语言 ABI 与协议兼容风险；后续改名已将这些代码和构建产物统一为 ScreenBridge 名称。仍保留的 `uulan` 标识只用于读取或清理旧版设置、安装、日志、Android 偏好和传输临时文件；局域网线协议没有因改名而改变。

## 当前安全限制

继承的协议是局域网直连协议，不提供屏幕流、键鼠、音频、剪贴板或文件传输的加密。连接密码不保护整条会话内容。当前代码仅适合可信局域网测试，禁止将 TCP/UDP 端口映射到公网。ScreenBridge 的应用层身份认证、端到端加密、自有信令、ICE 直连和 TURN 中继尚未实现。
