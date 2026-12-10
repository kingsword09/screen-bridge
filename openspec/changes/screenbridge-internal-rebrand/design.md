# Design

## Context

See proposal.md - Why. 桌面 Rust、Apple Swift package/FFI、Android JNI/Kotlin 与安装脚本目前共享一套协议和本机状态，但平台构建产物使用过多种上游内部名称。平台商店身份、签名密钥和网络线格式比源码模块名更稳定，必须与内部改名分开处理。

## Goals / Non-Goals

**Goals:**

- 让新源码、构建目标、JNI/FFI 绑定和产物使用 ScreenBridge 内部标识。
- 保留现有用户数据、平台更新身份和 Android 发布签名。
- 将旧 uulan 标识收敛为显式迁移、卸载和兼容别名。

**Non-Goals:**

- 不改变应用商店身份、会话握手或 v3 数据包格式。
- 不删除旧版数据或服务迁移代码。
- 不在本 change 实现公网信令、ICE、TURN 或 RDP/Apple 屏幕共享兼容协议。

## Decisions

### 内部标识统一，平台升级身份保持原样

Cargo crate/binary、Swift package/product/module、C header 与 FFI symbol、Android namespace/JNI 包路径及新产物统一采用 ScreenBridge 名称。Android `applicationId`、iOS/macOS bundle identifier 和 Android 签名证书保持已发布值；它们决定原位升级，不跟随源码 namespace 改名。替代方案是同时改所有标识，但这会让平台把更新识别成另一个应用，破坏原安装和授权。

### 新路径优先，旧路径只承担迁移

新安装把设置、日志、偏好、服务缓存和临时文件写入 ScreenBridge 路径。首次启动仅在新位置不存在时迁移旧目录；如果迁移受权限限制，继续从旧位置读写，避免启动后表现为空白配置。iOS UserDefaults 与 Android SharedPreferences 采用同样的“新键/新文件优先、旧值迁移后清理”策略。替代方案是每次运行都双写新旧路径，会长期产生分叉状态。

Windows 安装器与服务先停止旧 `uulan` 服务和进程，再安装 ScreenBridge 服务并迁移可读的主机配置；旧服务、注册表、安装目录和防火墙规则只在清楚识别为旧版时清理。Mac 安装脚本保留对旧 `.app` 路径的识别；代码签名脚本优先接受新的 ScreenBridge 配置，同时继续识别维护者现有的 uulan 签名证书。

### 网络协议和内容命名不隐式迁移

内部重命名不修改握手、会话加密、媒体包或 FFI 负载格式。已有连接端是否兼容由协议版本决定，不由模块名决定。文件传输遗留后缀和旧目录只用于识别、复用或清理，不因本次改名单独更换线协议内容。这样可以独立发布源码/安装迁移，同时避免两端因改名发生不必要的协议分叉。

## Risks / Trade-offs

- [旧数据目录无法重命名] → 新版回退到旧目录继续读写，并保持原数据，不把失败当作空配置。
- [Android namespace 与应用身份被混淆] → 保持 `applicationId` 和发布证书不变，只迁移源码 namespace 与 JNI 类名，并由 Android CI 构建升级包。
- [macOS 权限或签名识别受包内可执行文件改名影响] → 保持 bundle identifier 与签名身份，并在 Mac CI 构建后检查包结构；真实 Screen Recording/Accessibility 保留独立本机验收。
- [清理旧 Windows service 时误停用户进程] → 安装器在替换文件前按新旧服务名分别查询和停止，且安装成功后只注册 ScreenBridge 服务。
- [环境变量别名长期保留] → 旧名仅在读取配置处作为 fallback，文档和 CI 新写入统一使用 ScreenBridge 前缀。

## Migration Plan

先更新源码、头文件、package namespace 和构建脚本，再迁移各平台配置/服务路径与 installer。保留已发布 bundle/application ID 和签名证书后生成各平台包，运行 Rust、Swift、Android 单测及桌面/iOS/Android CI。出现问题时可回滚源码版本；旧目录、服务检测和签名别名保持可用，原有数据不会作为改名清理目标。
