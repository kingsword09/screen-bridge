# 当前外部 runner 与 iOS 签名前置条件只读复核

复核时间：2026-12-14T19:32:42Z（上海时间 2026-12-15 03:32:42）。本机工作树为 `abc37f2` 且含未提交改动。

## Rex 登记主机

- `BFS-windows`：`rex hosts check --json` 到达 SSH 认证阶段，但公钥与键盘交互认证均失败。没有提供或索取凭据，也没有在主机上执行构建、安装或测试命令。
- `server-node`：非交互检查未找到 Rex。没有安装远程服务，也没有改动远端 PATH。
- SSH 输出还提示本次 KEX 未协商后量子算法；该信息仅描述 SSH 管理链路，不说明 RDP/ScreenBridge endpoint 状态。

## 本机 iOS 与 Mac 录屏签名条件

- 获准的 `/Applications/ScreenBridge.app` 不存在。
- macOS Keychain 查询返回 1 个有效 codesign identity、其中 Apple Development identity 为 0。Provisioning Profiles 目录有 2 个文件；本次没有读取 profile 内容，因此不对其 bundle ID、App Group 或有效期作新判断。
- 本次未签名或构建 App/IPA、未安装或启动 App、未请求屏幕录制授权，也未启动 ReplayKit/MediaProjection。

因此当前仍无可用的 iOS App/Extension 真机签名验收条件；指定 Mac bundle 的 self-test 无法在此环境启动。Windows 原生 runner、iOS Development provisioning、真实公网 operator 配置及受控兼容 endpoint 仍是独立外部依赖；本检查不代替任一项验收。
