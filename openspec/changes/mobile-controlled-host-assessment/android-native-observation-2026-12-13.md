# Android 三分钟原生 Viewer 真机观测

## Scope

本记录归入 2026-12-13 工作快照；运行机器与 clock 工具报告的实际开始时间为 **2026-12-12T18:14:20Z**。保留原始时间，不把快照标签当作运行时间。

HUAWEI BKL-AL20（Android 10/API 29，8 核，1080×2160）通过真实 Wi-Fi LAN 向 Mac14,3（Apple M2）发送视频。用户已确认现在开始可见共享测试；使用 Android 正常 MediaProjection 系统对话框，没有更改 AppOps 或绕过权限。本次没有调用 macOS 屏幕采集，也没有变更或重复请求 Mac 录屏权限。

正常系统授权后，Agent 已运行并经历一次未开观测开关的 Viewer 预连接；180 秒采样为 warm 会话重新连接，不代表冷启动。采集内容仅为 Agent 设置页，并约每 15 秒通过本机 ADB 交替滚动；这是间歇变化内容，不能代表持续运动吞吐或 30 分钟热稳定。ADB 操作不是 ScreenBridge 远程输入能力。

结构化数值和采样见 [JSON 证据](android-native-observation-2026-12-13.json)。未保存截图、视频或原始会话日志。App 所属临时 UI XML 在读取后删除；凭据只在采样进程内存中读取，并通过 Viewer stdin 传递，没有进入 argv 或证据文件。

## Tested artifacts

| 对象 | 实际身份与范围 |
|---|---|
| 手机已安装 Agent | 0.1.0-agent/code100、debuggable；只读 ADB 流式计算 base.apk SHA-256 为 99784fbd8f8efd1ed5a74c309f5e226b38900829d46c332db31f0b50b2fb6947，53,774,020 bytes |
| Mac 原生 Viewer | 本地 target/release/screenbridge；SHA-256 9e35b4a4594313da62f14915882686b4df68caf45aea005cecfa0959073d53fe |
| 目标参数 | H.264、800×1600、30 fps、4000 kbps、lan-only；audio=false、clipboard=false |

该次手机安装包与当时本地构建的 Agent APK（7d2495da…3207）不同。因此本记录只绑定上述已安装包，不能作为新 APK 的设备验收、release signer 或升级验证。

## Observations

| 项目 | 结果与解释 |
|---|---|
| 资源采样时长 | 180.249 秒 |
| Viewer 数值采样 | 179 个约一秒窗口 |
| 收到完整帧 | 累计 665 帧，25,223,201 bytes |
| 提交显示层 | 区间计数合计 665 帧；不是物理呈现计数 |
| Viewer 窗口与显示层 | 179/179 窗口 visible，179/179 显示层 ready |
| 解码失败 | 观测累计最大值 0 |
| 首个 ready 观察 | Viewer controller 创建后 1124.412 ms；按一秒轮询，不是精确首帧，也不是冷启动或端到端延迟 |
| Agent CPU | /proc/PID/stat 的 utime+stime 差，CLK_TCK=100；单核口径 23.7949%，按 8 核归一化 2.9744% |
| Agent 内存 | TOTAL PSS 95,518→99,656 KiB（约 93.3→97.3 MiB）；仅起止值，非峰值 |
| 电池与温度 | AC 供电，100→100%，30→31°C；不能推导瓦特功耗 |
| 物理显示帧、屏幕到屏幕延迟、功耗 | unmeasured |

静态页加滚动的帧数不能与目标 30 fps 直接相除来判断持续负载性能。stdout 管道也可能使末尾区间未进入报告；数值只覆盖保留的观测窗口。采样不包含逐帧解码延迟、物理扫描、p50/p95 或屏幕到屏幕时间。

## Cleanup

测试程序终止其启动的 Viewer，并显式 force-stop 这次测试的 Android Agent。随后核验 MediaProjection=null、Agent 进程消失、Viewer 进程退出、隔离配置目录删除；预连接窗口的配置目录也已删除。此清理结果只证明测试结束释放资源，不替代 App 停止按钮、系统撤权或 ROM 生命周期验收。

## Remaining acceptance

本次增强真实 Android→Mac 连续收流与显示层证据；实际物理显示、完整端到端延迟和功耗仍未测，task 2.2 保持未完成。随后状态文案修复的新构建已另行完成 [更新包短测](android-ui-recheck-2026-12-13.md)，不与本次样本合并；持续动态内容与热状态仍需分别验证。
