# Tasks

## 1. 内部接口与平台模块改名

- [x] 1.1 将 Rust workspace crate/bin、Swift package/product/module、C FFI headers/symbols 和 JNI 绑定统一为 ScreenBridge 名称；运行 core、UI、mobile-FFI 测试与 Swift 语法检查。
- [ ] 1.2 将 Android Kotlin namespace、源文件包路径、Manifest 与测试迁移到 ScreenBridge；运行 Android 单元测试和 debug APK 构建。

## 2. 已安装应用和用户数据迁移

- [x] 2.1 保持 iOS bundle identifier、Android applicationId/签名和 macOS bundle identifier 不变；验证升级元数据及现有 Android 签名证书。
- [x] 2.2 迁移 Rust/macOS/iOS/Android 配置、偏好、日志和临时文件路径，并保留旧路径读取/清理逻辑；运行迁移测试，覆盖新旧目录同时存在时不覆盖新数据。
- [ ] 2.3 将 Windows 服务、缓存、安装目录和防火墙规则改为 ScreenBridge，并兼容停止/迁移既有 uulan 服务；运行 Windows workspace tests 和安装包构建。

## 3. 构建、打包与验收

- [x] 3.1 更新签名变量、FFI framework、安装器、self-test 与 CI 产物路径；本地检查 shell/YAML/Plist 和 UI preview。
- [ ] 3.2 运行 Windows、macOS、iOS、Android CI，核对安装升级身份与 ScreenBridge UI 预览，并确认会话线协议没有因改名而变化。
