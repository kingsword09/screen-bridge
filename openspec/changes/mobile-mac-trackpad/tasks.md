# Tasks

## 1. 协议与识别

- [x] 1.1 定义可选能力、加密控制消息、Mac 端输入与事件验证
- [x] 1.2 实现共享识别器、桥接与多指序列测试

## 2. 手机集成与验证

- [x] 2.1 接入 Android 会话设置、触摸与取消路径，测试并构建
- [x] 2.2 接入 iOS 会话设置、触摸与取消路径，构建验证
- [x] 2.3 交付调研报告、手势表与分层验证记录
- [ ] 2.4 验收 iOS 和 Android 真机至 Mac 的应用响应、系统拦截与手感
  - [当前真机验收依赖](../../../docs/mobile-mac-trackpad.md#当前真机验收依赖2026-12-13)：BKL-AL20 Android 实机与已配对 iPhone 12 可见；本机缺少此前获准的 `/Applications/ScreenBridge.app` bundle，现有工作树 app 为 ad-hoc 身份。当前没有 Apple Development identity 或已安装 provisioning profile。两台真机到 Mac 应用的连接、Safari/PDF/Finder 响应及系统冲突/手感均未测；需要恢复 Mac 授权身份与 iOS 安装签名后分别验收，2.4 保持未完成。
