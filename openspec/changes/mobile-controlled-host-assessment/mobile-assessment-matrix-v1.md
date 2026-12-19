# 移动被控版本、设备与生命周期矩阵 v1

## Scope

本矩阵于2026-12-13对照当前工作树源码整理，设备与构建证据主要来自2026-12-12。它补充[task4.1](tasks.md)的设备、权限、状态与建议汇总，不将当前开发快照视为已发布版本。change当前为5/9；Android完整媒体验收、iOS真机广播与最终跨端CI/网络矩阵仍未完成。

状态含义：`observed`表示指定设备和场景已有直接记录；`build_only`只证明编译或打包；`fixture_only`只证明单测或合成数据路径；`pending`表示缺该项设备证据；`unsupported`表示当前构建明确不提供。结果不能跨设备、版本、网络或证据层级继承。

## 版本与设备

| 平台与角色 | 配置范围 | 已有环境与证据 | 仍缺的验证 |
|---|---|---|---|
| Android controller | Android8/API26起；target API35；保持既有application ID；当前0.1.0/code100 | controller单测、Debug APK与合并manifest权限隔离检查通过；被控服务为无操作stub | 当前候选的完整控制端设备/桌面/公网回归及安装升级 |
| Android Agent | Android10/API29起；独立`.agent` ID；当前0.1.0-agent/code100 | HUAWEI BKL-AL20、Android10/API29、8核、1080×2160：正常系统授权、显式停止与LAN Wi-Fi视频收流`observed` | HUAWEI ROM的系统撤权、后台、旋转、锁屏及长期行为；完整显示延迟与功耗 |
| Android Agent | 同上 | Android15/API35模拟器：正常授权、显式停止、短时后台、ROTATION_90、正常授权的第二投射触发系统撤权`observed` | 其他API/ROM与物理设备；模拟器功耗和媒体表现不能替代真机 |
| iOS/iPadOS App与Extension | 两target最低iOS16；已打包unsigned IPA为0.1.0/build100 | Xcode26.2、arm64 Simulator App/Extension、device/simulator Rust staticlib/xcframework、unsigned device archive/IPA `build_only` | 最低支持版本与iPad覆盖；实际签名、共享组权限及安装升级 |
| iOS ReplayKit真机 | iPhone12、iOS26.5已配对 | 当前缺覆盖App、Extension、App Group与共享Keychain的Development签名 | 系统开始/停止、暂停/恢复、扩展异常、前后台/锁屏、真实v3收流与功耗均`pending` |
| iOS adapter合成验证 | macOS离屏像素、真实VideoToolbox、明确的C host fixture | 28项配置/心跳/停止/AVCC/编码检查`fixture_only`；不访问ReplayKit、Keychain或真机 | 生产Rust v3与ReplayKit/共享Keychain设备联合实验 |

最低版本分别依据[Android Gradle flavor配置](../../../mobile/android/app/build.gradle.kts)与[iOS project.yml](../../../mobile/ios/project.yml)。iOS开发build配置与打包脚本计算的build100不是同一个字段；本表版本行描述已打包unsigned IPA。具体发布限制见[发布准备度记录](../production-deployment-and-delivery-acceptance/evidence/release-readiness-2026-12-12.md)。

## 能力与授权边界

| 能力 | Android controller | Android Agent | iOS ReplayKit原型 |
|---|---|---|---|
| 屏幕共享 | `unsupported`；不含MediaProjection host | 每次共享须MediaProjection系统同意；只在Agent启动前台服务 | 主App准备配置不等于录屏；只有系统调用broadcastStarted后才接受视频样本 |
| 远程触控 | 不含被控输入服务 | `unsupported`；未集成AccessibilityService | `unsupported`；无任意App通用触控注入路径 |
| 远程键盘 | 不含被控输入服务 | `unsupported`；普通非root通用硬件键盘注入不作为能力 | `unsupported`；无任意App通用键盘注入路径 |
| 音频采集/发送 | 不是该版本的被控能力 | `unsupported`；不请求RECORD_AUDIO，host无音频发送adapter | `unsupported`；忽略AudioApp/AudioMic样本，不声明发送支持 |
| 后台共享 | 无被控采集；探针中的前台服务条件不能解释为支持共享 | 只依赖用户可见MediaProjection前台服务，可被系统终止，不保证锁屏/长期保持 | Extension自持媒体与transport；主App可被挂起，实际后台/锁屏仍`pending` |
| 剪贴板/文件/远端设置 | 不适用被控实验 | host不开放 | host不开放 |
| 系统提示与停止 | 无被控录屏流程 | 系统隐私提示与持续通知；通知和App停止按钮 | ReplayKit系统录屏指示；主App会话停止请求与系统停止入口 |

Android Agent manifest才声明`FOREGROUND_SERVICE_MEDIA_PROJECTION`与不可导出的MobileHostService；主manifest和controller stub不提供该服务或专用权限。当前Agent不声明AccessibilityService，不请求RECORD_AUDIO。用户拒绝或取消系统授权时保持stopped，不启动host；状态映射有单测，设备上的拒绝UI仍pending。见[Android权限说明](../../../mobile/android/AGENT-PERMISSIONS.md)、[Agent manifest](../../../mobile/android/app/src/agent/AndroidManifest.xml)、[主manifest](../../../mobile/android/app/src/main/AndroidManifest.xml)和[能力模型](../../../mobile/android/app/src/main/java/io/github/kingsword09/screenbridge/model/MobileHostCapabilities.kt)。

iOS App Group只保存非敏感配置/状态；凭据经同设备、解锁可读的共享Keychain一次性读取并删除，准备期两分钟。两target源码entitlement一致不证明实际provisioning权限。共享组或Keychain不可用时失败，不回退普通文件或UserDefaults存密码。见[iOS广播实验](../../../mobile/ios/BROADCAST-EXPERIMENT.md)与[共享会话桥接](../../../mobile/ios/Shared/BroadcastSession.swift)。

## Android生命周期

图对应[Agent服务](../../../mobile/android/app/src/agent/java/io/github/kingsword09/screenbridge/service/MobileHostService.kt)、[授权结果UI](../../../mobile/android/app/src/main/java/io/github/kingsword09/screenbridge/ui/SettingsTab.kt)与[状态决策](../../../mobile/android/app/src/main/java/io/github/kingsword09/screenbridge/model/MobileHostLifecycle.kt)。consent、cleanup仅为图示阶段，不是新增MobileHostState值。

```mermaid
stateDiagram-v2
    [*] --> stopped
    stopped --> consent: 用户点击授权
    consent --> stopped: 拒绝或取消，记录原因
    consent --> starting: RESULT_OK与有效参数
    starting --> authorized: 前台通知建立，取得投射
    starting --> cleanup: 参数或启动失败
    authorized --> streaming: 首个有效H.264 access unit交给本地v3 host adapter
    authorized --> cleanup: 启动失败、15秒无首帧或系统撤权
    streaming --> streaming: 短时后台，前台服务继续
    streaming --> streaming: 旋转调整显示并请求IDR
    streaming --> cleanup: 主动停止、撤权、编码或时钟失败
    cleanup --> stopped: 关闭host并释放采集资源
```

streaming只在host已启动后有首个有效H.264 access unit被交给本地adapter时触发，不证明viewer已连接、host已通过网络接受帧或远端已显示；设置页另以hasViewer和hostAcceptedFrames报告相应事实。没有viewer时adapter可能暂缓发送；局部Rust loopback验证其在已认证控制/Hello后、UDP `U_HELLO`前会把access unit放入有界repair history，而这不代表真实Android服务/设备运行。15秒没有任何有效首帧时，服务会停止本次共享并报告错误。服务返回START_NOT_STICKY，不在进程重建后自动恢复捕获；下一次共享仍走正常系统授权。系统直接杀进程不保证执行onDestroy，不能计为已验证的清理callback；新进程默认stopped。

| 事件 | 源码行为 | API29 BKL-AL20 | API35模拟器 |
|---|---|---|---|
| 同意录屏 | 取得投射、注册callback并建立显示/编码/host | `observed` | `observed` |
| 拒绝或取消 | stopped与原因，不启动服务 | 状态映射`fixture_only`；设备UI `pending` | 设备UI `pending` |
| App/通知停止 | 停止标志后释放host、VirtualDisplay、Surface/编码器、projection与线程；不误报撤权 | `observed`，projection=null | `observed` |
| 系统撤权 | callback报告stopped与重新授权原因，再停止服务 | `pending` | `observed`，第二投射替代Agent后FGS/显示/projection释放 |
| 应用后台 | 只依赖前台服务，不承诺永久运行 | `pending` | 短时`observed` |
| 屏幕旋转 | 保持协商尺寸，调整DPI/缩放并请求关键帧；失败停止 | `pending` | ROTATION_90 `observed` |
| 锁屏/系统杀进程/长期后台 | 不承诺继续共享或callback必达 | `pending` | `pending` |
| 无效Surface PTS | 拒绝零值、会话前、未来、倒退、过期及无界校准；停止而不伪造采集时间 | 正常PTS `observed`；异常输入`fixture_only` | 异常输入`fixture_only` |

API35撤权试验使用独立testOnly helper正常取得第二投射，未改appops、提权或采集画面；helper已卸载。该结果不扩大为HUAWEI ROM已验证。来源见[tasks2.1](tasks.md)与[Android设备观察](android-video-observation-2026-12-12.md)。

## iOS Extension与App状态

图对应[BroadcastUploadHandler](../../../mobile/ios/Broadcast/BroadcastUploadHandler.swift)、[视频pipeline](../../../mobile/ios/Broadcast/BroadcastVideoPipeline.swift)与[App controller](../../../mobile/ios/Sources/Core/BroadcastHostController.swift)。prepared、cleanup、lost为流程/UI阶段；Extension实际phase是authorized、streaming、paused、stopped、failed。

```mermaid
stateDiagram-v2
    [*] --> idle
    idle --> prepared: 写配置与一次性Keychain凭据
    prepared --> idle: 准备过期，不启动捕获
    prepared --> authorized: 系统开始广播，验证并消费凭据
    prepared --> failed: 配置、共享组或凭据失败
    authorized --> streaming: 有效样本编码并提交adapter
    streaming --> streaming: 心跳独立记录viewerConnected
    authorized --> paused: 系统暂停
    streaming --> paused: 系统暂停，关闭编码与host
    paused --> authorized: 系统恢复，等待样本重建媒体
    authorized --> cleanup: 系统完成或本会话停止
    streaming --> cleanup: 系统完成或本会话停止
    paused --> cleanup: 系统完成或本会话停止
    cleanup --> stopped: 清理媒体与凭据后回报
    authorized --> failed: 配置、状态读写或媒体失败
    streaming --> failed: 配置、状态读写或媒体失败
    paused --> failed: 配置或状态读写失败
    authorized --> lost: App观察到心跳失效
    streaming --> lost: App观察到心跳失效
    paused --> lost: App观察到心跳失效
```

lost是App对状态不可用的判断，不表示收到系统异常退出callback，也不证明远端物理显示已停止。App只接受同session ID、uptime与墙上时间均在五秒内的心跳；其他录屏/AirPlay不作为本会话共享证据。详细UI可显示暂停；共享能力汇总currentState仅映射有效authorized/streaming，其他情况保守为stopped。

Extension每秒检查配置与停止请求；停止文件不存在视为无请求，损坏或读取失败会终止共享，配置被替换也终止。编码中超过十秒无回调会失败；静态页面无输入不单凭静默触发watchdog。失败路径先清理媒体再结束广播，正常broadcastFinished也安排清理；系统强杀callback、共享文件保护与锁屏仍需真机验证。28项合成检查仅覆盖部分状态/编码/释放，不覆盖真实ReplayKit、共享Keychain权限或异常进程生命周期。

## 媒体与资源观察限度

| 项目 | Android证据 | iOS证据 |
|---|---|---|
| 视频与上限 | MediaProjection→MediaCodec H.264 Annex-B→v3；长边1600/短边900、目标30fps/4Mbit/s；BKL协商800×1600 | ReplayKit→Core Image→VideoToolbox H.264→Annex-B→v3 C adapter；长边1280/短边720、最高30fps/4Mbit/s；真实系统样本`pending` |
| 帧率/队列 | 编码前KEY_MAX_FPS_TO_ENCODER；44.06秒样本最高窗口26.1fps，静态页/滚动非持续运动吞吐 | 编码前节流、一个等待样本+一个编码中样本、像素池上限；合成编码`fixture_only` |
| 接收/显示 | headless41窗口未报丢帧；native21采样、135帧收到并交显示层、ready/visible、decode失败0 | C fixture接受帧不等于生产v3或设备viewer收流 |
| CPU/内存 | headless按8核归一化CPU3.628%；PSS约91.3→93.6MiB | 真机资源/Extension内存压力`pending` |
| 电量/热状态 | 100→100%、AC供电、30→30°C，不能推导功耗 | `pending` |
| 延迟 | Surface提交到收齐的非空窗口均值平均22.395ms，非逐帧p50/p95，不含解码/物理显示 | PTS未确认native clock来源，capture_us=0表示未知并排除延迟统计 |

显示层enqueue/ready不等于屏幕实际扫描呈现；displayed_frames与完整capture_to_display仍未测。旧Android约0.73ms漏计编码，只代表旧实现编码输出到收齐，已撤销作为采集延迟证据。完整数值和误差见[Android设备观察](android-video-observation-2026-12-12.md)。

共享Rust host保持视频只读、PAKE/认证加密与NACK；历史重传缓存同时限32帧/8MiB，已接受连接（含活跃及待认证）总数限4。停止覆盖认证前、认证后未Hello及活跃连接，节流等待可取消。这些是软件测试边界，不证明各平台实际内存或网络表现。见[mobile_host.rs](../../../crates/mobile-ffi/src/mobile_host.rs)。

## 后续验收与交付限制

1. Android继续获准真机的持续动态内容、屏幕到屏幕测量与供电/功耗边界，补拒绝UI、HUAWEI撤权/后台/旋转/锁屏；不以本机编码指标或模拟器功耗完成2.2。
2. iOS取得覆盖App、Extension、App Group和共享Keychain的合法签名后，验证系统开始/停止、暂停/恢复、配置过期、扩展异常、App前后台与锁屏，再验证生产v3 viewer和资源消耗。unsigned IPA不能直接证明可安装或可分发。
3. 音频、触控和键盘持续不支持；新增能力需另行设计权限、adapter/协议、停止行为和设备验收，不从录屏成功推导。
4. 为当前候选跑Android/iOS/桌面CI及移动控制端、LAN v3/ICE direct/TURN relay回归，记录真实commit/tag。历史CI、局部本地构建、loopback或fixture不能补齐最终矩阵，task4.1继续未完成。
5. Play/App Store分发、签名组权限、安装升级和独立安全审阅尚无最终通过结论；本change仍为可行性评估，不承诺完整移动远控或后台静默共享。

## Verification

本次只新增汇总与task4.1链接，不启动设备、录屏、网络会话或签名。检查范围为OpenSpec strict、本地文档链接和空白检查；已有设备/构建结果链接原证据，不因编写本矩阵将待验项改成通过。

