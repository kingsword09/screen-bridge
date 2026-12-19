# Android 当前产物三分钟真实收流复测

## Scope

本记录属于 2026-12-13 工作快照；实际运行 UTC 以 [JSON](android-current-native-observation-2026-12-13.json) 为准。用户明确同意“可以，现在开始”，随后通过 HUAWEI 的正常系统录屏确认启动本次可见共享。没有更改 AppOps、复用投射 token 或操作 macOS 录屏权限；Mac 仅作为 viewer。

HUAWEI BKL-AL20（Android 10/API29、8核）通过真实 Wi-Fi LAN 向 Mac14,3（Apple M2）发送 H.264 视频。请求为 800×1600、30fps、4000kbps，audio/clipboard=false。内容是 Agent 设置页，每约15秒通过本机 ADB 交替滚动，不是持续动态内容负载。

## Artifact binding

| 对象 | 本次实际字节 SHA-256 |
|---|---|
| 手机已安装 Agent，0.1.0-agent/code100、Debug | fbc01c120fcea61bdd2b07475264a2245dc2c224070138625cb765269ae3caf3 |
| Mac viewer executable，arm64、本地 release build | cc53bafc2014e7f9349d1da5a710a164242c921df3f3b34427453c38a879452c |

测试前通过只读 ADB 流式读取已安装 base.apk 校验 hash，并核对本机 viewer hash。凭据仅在采样进程内存和 viewer stdin 之间传递，不进入 argv、报告或保留日志。临时 UI XML 读后删除，未保存屏幕/视频内容。

这次记录独立于 [旧安装包三分钟观测](android-native-observation-2026-12-13.md) 与 [新 Agent/旧 viewer 短测](android-ui-recheck-2026-12-13.md)，不得替换其历史哈希。后续产物若重建，应另外绑定新 hash。

## Observations

| 观测 | 结果 |
|---|---|
| 资源采样时长 | 180.714秒 |
| Viewer 统计采样 | 177个 |
| 累计完整帧 | 661帧，24,910,771 bytes |
| 提交显示层 | 区间计数合计661帧 |
| 解码失败 | 0 |
| 窗口可见 / 显示层 ready | 均177/177 |
| 首个 ready 观察 | 1550.691ms；约1秒轮询，计时从 ViewerWindow 实例开始 |
| Agent CPU | 单核口径28.0278%，按8核归一化3.5035% |
| Agent PSS | 99,292→101,960KiB（约97.0→99.6MiB） |
| 电量与温度 | AC供电，100→100%，30→31°C |
| 物理呈现、完整端到端延迟、功率 | unmeasured |

本次为正常授权后的新 host 会话与当前 viewer 的首次连接；ready 轮询不代表精确握手或冷启动首帧。静态页与间歇滚动的帧数不能证明持续30fps能力。充电时电量/温度不是功耗测量，也不支持持续热稳定结论。原生stdout管道缓冲与退出可使末尾统计窗口未进入报告，数值只覆盖保留窗口。ADB采样本身有额外负载；本次条件未与历史测试严格配对，不能据此声称性能提升或退化。

## Cleanup and acceptance

测试终止所启动的 viewer 并 force-stop 本次 Agent，确认 MediaProjection=null、Agent进程消失、viewer退出、隔离配置删除，报告 failures=[]。清理仅证明本次资源释放；App停止按钮和系统撤权另见既有独立记录。

本次增加当前 Agent 与当前 Mac executable 的真实收流和显示层证据；物理呈现、完整端到端延迟、持续负载和功耗尚未测量，task 2.2 保持未完成，其他设备/公网/升级门槛不因本次测试改变。
