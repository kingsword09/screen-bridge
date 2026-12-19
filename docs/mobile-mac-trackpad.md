# 用 iPhone、iPad 和 Android 手机操作 Mac 触控板

2026-12-13 · ScreenBridge v3 · 实验功能

## 结论和使用方法

常用的单指、双指、三指和四指操作可以在手机上实现。手机先判断用户的动作，Mac 再分发鼠标事件、带阶段的手势事件或固定快捷键。应用内的捏合与旋转有连续增量，切换空间等动作在抬指时执行一次。当前方案无法承诺所有应用都和连接实体妙控板时表现一致。

1. 更新手机控制端和 Mac 被控端。Mac 需要屏幕录制和辅助功能权限。使用 ScreenBridge 会话连接。
2. 打开会话控制面板，在「快速操作」选择触控板模式，关闭游戏模式，开启「Mac 多指手势」。只有 Mac 报告支持时才出现开关。设置会在手机上保存。
3. 先把远程指针移到要操作的网页、PDF 或图片上。应用快捷键作用于有焦点的窗口，必要时先单击。可在「关于」查看手势。
4. 需要放大手机里的远程画面时，关闭增强开关。原有双指 1–4 倍本地缩放、平移和三指中键随即恢复。直触、游戏、Windows 和只读移动主机会话沿用原有行为。

## 对照 Apple 手势清单

基准为 Apple 的[多点触控手势](https://support.apple.com/en-us/102482)、[快捷键](https://support.apple.com/en-us/102650)、[三指拖移](https://support.apple.com/en-us/102341)和[用力点按](https://support.apple.com/en-us/102309)。下表描述代码发送的动作。应用响应和手机真机手感仍需验证。

| 手指动作 | 开启后的行为 | 实现与差异 |
|---|---|---|
| 单指移动、轻点、双击 | 移动指针、主键点击、双击 | 沿用本地指针加速和远端鼠标事件 |
| 单指长按后移动或双击按住 | 拖动 | 左键按住，抬指释放 |
| 双指轻点 | 辅助点按（右键） | 等约 280 ms 区分双击。双击时不先打开菜单 |
| 双指双击 | 智能缩放 | AppKit smartMagnify，适用于支持的网页、PDF 等 |
| 双指上下或横向滑动 | 连续像素滚动 | 有开始、变化、结束和取消阶段，沿用自然滚动偏好。未模拟松手后的惯性曲线 |
| 双指捏合、张开 | 连续缩小、放大远端内容 | magnify。手机画面比例保持不变 |
| 双指绕中心转动 | 连续旋转 | rotate。应用自行决定是否响应或吸附到固定角度 |
| 双指横扫翻页 | 向右返回、向左前进 | 需单独开启。用 ⌘[、⌘]。编辑器可能将其解释为缩进等其他操作，默认保留横向滚动 |
| 双指从右边缘向左滑 | 通知中心 | Fn-N。手机系统返回手势或侧栏可能优先接收，宜折叠侧栏 |
| 三指轻点 | 查词 | ⌃⌘D。依赖指针或选中文字，无法覆盖日期、地址等全部数据检测器 |
| 三指拖移 | 按下左键并随指针移动 | 需单独开启。首次抬指即放下，无拖移锁定。此时保留四指滑动管理桌面 |
| 三指或四指上滑 | 调度中心 | ⌃↑ |
| 三指或四指下滑 | 当前应用的所有窗口 | ⌃↓，即 App Exposé |
| 三指或四指横滑 | 左滑去右侧空间，右滑去左侧空间 | ⌃→ 或 ⌃←。相邻空间可包含全屏应用。先准备两个空间 |
| 四指张开 | 显示桌面 | Fn-F11 |
| 四指收拢 | 显示应用列表 | Fn-Shift-A。目标为新版 Apps 或旧版启动台，依赖系统版本和键盘设置 |
| 用力点按、分级压力、实体触觉 | 无硬件等价物 | 手机有轻触提示，查词等结果可单独触发。不能再现 Mac 传感器、压力绘画或触觉曲线 |

系统快捷键可能被禁用、重设或受键盘布局影响。Mac 的触控板偏好不会自动同步到手机。当前一次只锁定一种连续手势，不支持同时缩放并旋转，也不向任意第三方应用暴露原始手指轨迹。左右空间、窗口概览等没有随手指进度推进或回弹的系统动画。

## 开源项目给出的证据

以下链接固定到本次查看的源码版本。实现独立编写，没有引入这些项目的代码、二进制或新依赖。

| 项目与源码 | 观察 | 对本项目的选择 |
|---|---|---|
| KDE Connect 的 [Android](https://github.com/KDE/kdeconnect-android/blob/d59794cda6ad7c1d1a5ccb8db666d2a81b9b9d68/src/main/java/org/kde/kdeconnect/plugins/mousepad/MousePadActivity.kt)、[iOS](https://github.com/KDE/kdeconnect-ios/blob/916e7441982d2120fff4f95ed1e22071ed338e51/KDE%20Connect/Plugins%20and%20Plugin%20Views/RemoteInput/RemoteInputView.swift) 和 [Mac 接收端](https://github.com/KDE/kdeconnect-kde/blob/2465366943416a6144a7590284d299897ccabb7d/plugins/mousepad/macosremoteinput.mm) | 移动端处理游标、点击、滚动，Mac 生成鼠标和键盘事件。所查文件带 GPL 等许可选项 | 复用本项目现有鼠标输入与权限链路。单纯传滚轮缺少旋转、智能缩放等语义 |
| Calf Trail [WebTrackpad](https://github.com/calftrail/Touch/tree/a7cf7f247ed626e3873a79d0c1091dcc45a0a2d8/WebTrackpad) 和 [TouchSynthesis](https://github.com/calftrail/Touch/tree/a7cf7f247ed626e3873a79d0c1091dcc45a0a2d8/TouchSynthesis) | 早期实例已经能将浏览器端的尺度变化在 Mac 上转成缩放。另有平移、缩放和转角的判别实验 | 这一方向有可复现基础。旧项目的传输与事件构造不适合直接放入现代远控 |
| Hammerspoon [newGesture](https://github.com/Hammerspoon/hammerspoon/blob/f3928953b584a91ed74d0402ddd6dfb2f9b97629/extensions/eventtap/libeventtap_event.m#L84) 和 [TouchEvents](https://github.com/Hammerspoon/hammerspoon/blob/f3928953b584a91ed74d0402ddd6dfb2f9b97629/extensions/eventtap/TouchEvents.c#L347) | 可构造缩放、旋转、智能缩放及滑动。仓库主许可为 MIT，所查 [eventtap 目录另有 Touch 的 GPL-2.0-or-later 声明](https://github.com/Hammerspoon/hammerspoon/blob/f3928953b584a91ed74d0402ddd6dfb2f9b97629/extensions/eventtap/LICENSE.md) | 将事件格式事实与本机 AppKit 读取结果交叉验证。不复制其事件序列化实现 |
| [SensibleSideButtons](https://github.com/archagon/sensible-side-buttons/blob/f24c0ced598325182fa4c4a38f57223530a47adc/SensibleSideButtons/EventMaker.swift) | GPL 项目借导航手势扩大后退和前进的适用范围，涉及序列化字段和阶段 | 横向滚动优先，明确提供可选翻页快捷键。切换页面的应用差异需要逐个测量 |
| [Mac Mouse Fix](https://github.com/noah-nuebling/mac-mouse-fix/blob/eccb787b86e872aa486ab5c4fdb4d23f01ddd3ee/Helper/Core/Touch/TouchSimulator.m#L99) | 源码记录了 Dock 滑动在 macOS 27 的事件依赖变化和结束阶段卡住的问题。项目受[自定义许可](https://github.com/noah-nuebling/mac-mouse-fix/blob/eccb787b86e872aa486ab5c4fdb4d23f01ddd3ee/License)约束 | 采用固定系统快捷键实现窗口和桌面操作。未引入其 Dock 或 HID 实现 |
| [VoodooInput](https://github.com/acidanthera/VoodooInput/tree/d897813718c2ef9ad143b6a86240fe52dcb1693e) | GPL 内核扩展能为特定驱动模拟 Magic Trackpad 2，README 明确需要配套多点触控驱动 | 可作为设备级研究依据，无法直接作为普通手机控制端或通用 Mac 应用组件交付 |

## 为什么需要两层处理

**手机端知道手指位置，系统可能先取走某些触点。** iOS 用 [UIGestureRecognizer](https://developer.apple.com/documentation/uikit/uigesturerecognizer) 接收直接触摸，增强期间关闭显示视图上的 UIKit 编辑交互，减少三指撤销冲突。iPad 系统多任务和辅助功能仍可优先。Android 的 [MotionEvent 指针索引可能变化](https://developer.android.com/develop/ui/views/touch-and-input/gestures/multi)，[边缘导航](https://developer.android.com/develop/ui/views/touch-and-input/gestures/gesturenav)和部分厂商的三指截屏也可能中断应用。手指能否被系统完整交给应用，需要按设备确认。

**Mac 有明确的手势接收接口，系统级合成存在空缺。** [NSEvent](https://developer.apple.com/documentation/appkit/nsevent) 支持读取手势类型、阶段、角度和尺度。[CGEvent](https://developer.apple.com/documentation/coregraphics/cgevent) 提供公开的键盘、鼠标和滚轮构造接口。所查 SDK 没有承诺稳定的系统级多指缩放、旋转与智能缩放构造接口。实验实现将未公开的数值字段隔离在 Mac 主机，本机先验证 AppKit 能否读出事件类型和开始阶段，通过后才声明扩展。系统更新后字段仍可能失效，发布前应复测，尤其需单独评估商店分发兼容性。

**虚拟 HID 需要单独论证。** Apple 在 macOS 15 起提供 [CoreHID.HIDVirtualDevice](https://developer.apple.com/documentation/corehid/hidvirtualdevice)，另有[虚拟 HID 驱动授权说明](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.hid.virtual.device)。能够创建虚拟设备并不能证明系统会把任意多点报告交给 Apple 的触控板识别栈。项目还支持 macOS 13 和 14。如果后续要求桌面动画全程跟手，需要额外验证设备匹配、授权、签名分发、系统升级和断连后的触点释放。

## 代码与验证边界

- [共享识别器](../crates/mobile-ffi/src/trackpad.rs)按会话工作。手机以 pt 或 dp 提供触点，计算质心、平均半径和双指连线角度。用模 180° 的角差避免索引颠倒造成突然旋转。首次识别锁定意图，多指操作中途加指会取消已开始的连续手势，抬指后的残余触点不转成单指点击。
- 双指意图的初始阈值为平移 9、指距变化 12、旋转 7° 且弧长足够。多指滑动主轴至少 48，四指开合的跨度变化至少 36。依据设备实测再校准。右键延迟只影响增强模式。
- [协议](../PROTOCOL.md)在原 v3 成功握手尾部声明 TP1，使用同一认证加密 TCP 连接。每条手势负载 6 字节，只有动作、阶段和有界增量。没有上传原始触点流。普通鼠标移动和拖动沿用已有鼠标路径。[Mac 接收器](../host/Sources/ScreenBridgeMac/MacTrackpad.swift)拒绝未知值、错误长度和阶段错配，释放输入及断开时取消连续动作。

### 在本机复核的结果

环境为 Apple Silicon、macOS 27.2.1、Xcode 26.2。测试日期为 2026-12-13。

| 层级 | 复现入口 | 观察 |
|---|---|---|
| 共享识别与协议 | `cargo +1.100.1 test -p screenbridge-core -p screenbridge-mobile-ffi` | 123 + 16 项通过。覆盖平移、缩放、旋转、重排、取消、拖移、双击和方向映射 |
| 加密回环 | 上述测试中的 `mobile_trackpad_over_secure_control_stream` | 本机模拟 Mac 走真实 v3 握手及移动 C 接口。支持时收到缩放开始、增量 0.2、结束、调度中心，旧版路径收到零条扩展消息 |
| Mac 事件 | `tools/test-mac-trackpad.sh` | 覆盖字段检查、AppKit 类型、阶段、符号、数值和十种快捷键的按下与释放配对 |
| Mac 窗口服务器 | `tools/test-mac-trackpad.sh --self-delivery` | 仅投递到测试进程自身。AppKit 队列依次收到三条缩放、三条旋转及一条智能缩放。未向当前用户窗口或系统发送快捷键 |
| Mac 构建 | `swift build --package-path host --product ScreenBridgeMac` 和 `cargo +1.100.1 build -p screenbridge` | 两者通过。默认 Rust 1.97.1 构建完整客户端时现有 gpui-pre-macros 的 trim_prefix 不可用，切换工具链后通过 |
| Android | `tools/build-android-ffi.sh` 后在 mobile/android 运行 `./gradlew :app:testControllerDebugUnitTest :app:testAgentDebugUnitTest :app:assembleControllerDebug :app:assembleAgentDebug` | Controller 与 Agent 各 52 项测试通过，两种 Debug APK 均生成。两个版本的测试包含相同共享用例 |
| iOS | `tools/build-ios-ffi.sh` 和 `tools/build-ios.sh --skip-ffi`，再用相同工程编译 generic/platform=iOS，CODE_SIGNING_ALLOWED=NO | 模拟器与未签名手机目标构建通过，未安装到个人设备 |

这些测试验证了动作识别、传输、事件投递和构建。它们没有测量真机触摸到目标应用重绘的延迟，也没有验证各应用对合成事件的处理或系统快捷键是否启用。

### 真机验收清单

对 iPhone、iPad 和至少一台 Android 实机分别执行，记录机型、系统版本、Mac 版本、应用版本与自定义快捷键。每项区分手机未收到手势、Mac 未收到动作、目标应用未响应三种情况。

1. Safari 打开有历史记录的网页，预览打开多页 PDF 和一张可旋转图片。连续缩放、智能缩放和旋转，观察是否发生意外右键或本地画面缩放。横扫翻页开关分别测横向滚动与前进后退。
2. Finder 打开两个窗口并准备两个空间。三、四指四向滑动，验证方向、只触发一次和取消。四指开合及双指右边缘内扫分别检查桌面、应用列表和通知中心。
3. 开启三指拖移，拖动窗口并中途加指、退后台、断开网络、重连，检查鼠标是否松开。长按、双击、外接键鼠与系统三指截屏要一起回归。
4. 对旧版 Mac、Windows、只读会话、直触和游戏模式复核无增强路径。弱网下用高速摄影测量实际输入到显示延迟，分别记录误触、丢失和重复动作，避免从协议往返时间推断手感。

### 当前真机验收依赖（2026-12-13）

本轮只读环境核查发现：HUAWEI BKL-AL20/API29 Android 实机当前通过 ADB 在线；iPhone 12 当前为已配对、可用状态。Mac 已安装的代码签名身份只有 Developer ID Application，没有 Apple Development 身份；`profiles status -type provisioning` 报告 provisioning profile 未安装。用户此前指定的 Screen Recording 授权 bundle `/Applications/ScreenBridge.app` 当前不存在；工作树中的 `dist/ScreenBridge.app` 为 ad-hoc 签名，不能据其存在推断它拥有原 bundle 的 TCC 授权。当前 release executable SHA-256 为 `f38dadf5…b5477770`，之前 Apple Silicon 上 7 个 AppKit 事件投递样本使用另一个 macOS 构建，且投递目标为独立测试进程，不是目标应用响应。

因此 2.4 尚无 iOS 或 Android 真机到已获授权 Mac 应用的会话记录。完成该项需要恢复同一受信任的 Mac app bundle/签名身份与授权，并为 iPhone App 及 Android Controller 准备可安装构建；之后逐个在 Safari、PDF、图片与 Finder 窗口中验证应用响应、系统手势拦截、取消释放和实际手感，按设备分别记录。系统快捷键可能切换窗口/空间，真机测试需在用户可观察的测试窗口中进行。模拟器、加密 loopback、Mac 测试进程自投递和本地 APK/IPA 构建均不代替此项验收。
