# Proposal

## Why

ScreenBridge 已有自托管信令/TURN 部署模板和 Windows、macOS、Android、iOS 的独立构建/发布流程，但仓库尚未定义从“可构建”到“可运营、可升级、可恢复”的共同验收标准。正式交付前需要验证真实 DNS/TLS/防火墙和 ICE/TURN 路径、服务重启与凭据轮换，并检查各平台安装包、身份迁移及真实设备回归；CI 成功不能替代这些生产与设备证据。

## What Changes

- 定义自托管信令/TURN 服务的上线前配置检查、公开可达性验证、直接/中继会话验收、健康检查、重启恢复、证书续期和 TURN 共享密钥轮换流程。
- 定义各平台发布产物的版本、签名/应用身份、校验和、安装/升级/回滚证据；将 CI 构建、设备/网络矩阵和安全审阅作为不同验收证据记录。
- 为当前开发部署、签名身份和物理设备不可用的场景保留明确的待执行项；不以本地 loopback、模拟器、CI 构建或端口扫描冒充公网、升级或真机验收。
- 不替代已完成的 ICE/TURN 协议实现、安全会话实现或平台打包脚本；本 change 补足上线和交付验收行为。

## Capabilities

### New Capabilities

- `self-hosted-service-operations`: ScreenBridge operators configure, validate, monitor and recover their own signaling/TURN deployment without exposing secrets or claiming an untested network path.
- `cross-platform-release-readiness`: Release candidates carry verified platform identity and artifact evidence, preserve supported upgrade paths, and report device/network/security acceptance gaps.

### Modified Capabilities

无。现有 `session-security` 行为不变；本 change 定义其发布审阅证据，不重写会话加密要求。

## Impact

- `deploy/connectivity/` 的 Compose、Caddy、coturn 配置和运行手册；信令服务健康端点、启动配置检查及运维/回归脚本。
- `.github/workflows/`、`tools/package-*.sh`、Windows installer 与发布说明/校验和；Android 双 flavor 签名、iOS unsigned IPA、macOS Developer ID 与 Windows installer 的不同身份边界。
- 新增 OpenSpec 运维和发布验收能力、真实 endpoint/设备证据矩阵与上线门槛；涉及的 DNS、证书、TURN 密钥、Windows/Mac 主机和移动设备均由操作员提供，不写入仓库或日志。
