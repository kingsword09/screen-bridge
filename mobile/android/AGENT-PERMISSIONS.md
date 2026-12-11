# Android Agent 权限与生命周期

Android Agent 是独立的仅观看评估版本，最低支持 Android 10（API 29）。它与原有 controller 并装：controller 保留 `io.github.kingsword09.screenbridge` application ID；Agent 使用 `io.github.kingsword09.screenbridge.agent`，并且只有 Agent manifest 声明 `FOREGROUND_SERVICE_MEDIA_PROJECTION` 和 `.service.MobileHostService`。

启动前，用户必须在 Agent 的“移动被控能力”设置中点击授权按钮，并在 Android 系统的 MediaProjection 对话框中确认屏幕录制。拒绝或取消授权时服务保持 `stopped`，界面显示原因，不启动 host。授权只传给本次前台服务，不写入配置或复用到下一次启动。

录制期间，Android 显示 MediaProjection 隐私提示和持续前台通知。通知提供“停止共享”操作；系统撤销录屏或用户停止服务后，Agent 报告 `stopped`，关闭 v3 host、释放 VirtualDisplay、编码器与采集线程，并清除进程中的 host 密码。服务不会在进程重建后自动恢复屏幕采集。

Android Agent 当前不请求 `RECORD_AUDIO`，也不声明 `AccessibilityService`。因此音频采集、远程触控、通用键盘注入、剪贴板和文件操作均不可用；尤其不能从 MediaProjection 授权推断输入能力。触控若要启用，必须作为独立能力另行实现并由用户显式启用 Accessibility 权限。

应用切后台时只依靠用户可见的 MediaProjection 前台服务维持短期评估会话；系统仍可能终止进程，锁屏也不保证继续共享。屏幕旋转会重配 VirtualDisplay 并请求新的关键帧。目标尺寸上限为 1600×900、30 fps；这些限制不代表已达到特定延迟或功耗指标。

| 状态/事件 | Agent 行为 | 验证状态 |
|---|---|---|
| 用户拒绝系统录屏授权 | 保持 `stopped`，显示可理解的原因 | 状态映射有单元测试；设备 UI 尚待验证 |
| 用户主动停止前台服务 | 关闭采集与网络 host，保持 `stopped` | 代码路径已实现；设备生命周期尚待验证 |
| 系统撤销 MediaProjection | 报告需要重新授权并停止会话 | 状态映射有单元测试；设备回调尚待验证 |
| 应用切到后台 | 前台通知显示共享状态；不承诺系统不会结束服务 | 尚待设备/系统版本矩阵验证 |
| 屏幕旋转 | 调整 VirtualDisplay 并请求关键帧 | 代码路径已实现；方向与资源释放尚待设备验证 |

本实验会把当前屏幕内容发送给局域网内通过 ScreenBridge v3 PAKE 认证的 viewer。开始前应确认画面中没有不希望共享的内容；停止方式为 Agent 通知中的“停止共享”或系统 MediaProjection 停止入口。Android Agent 不应被描述为后台静默控制或完整远控。
