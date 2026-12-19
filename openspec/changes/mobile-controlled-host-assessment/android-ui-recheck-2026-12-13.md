# Android 更新包与会话状态复测

## Scope

本记录属于 2026-12-13 工作快照；实际运行 UTC 见 [JSON 证据](android-ui-recheck-2026-12-13.json)。这是同一 HUAWEI BKL-AL20 → Mac14,3 LAN 的短时冒烟，与 [三分钟旧安装包观测](android-native-observation-2026-12-13.md) 分别绑定产物。

真实共享时，原设置页仍沿用静态探针的“需要用户确认屏幕录制”，停止后的指标也未标为历史。新增 MobileHostPresentation 从当前服务状态生成展示：本次授权与共享状态、观看端连接、已停止，以及当前/历史指标。controller、unsupported 和输入/音频探针不因共享状态被升级为可用。权限请求、服务启动、采集和 v3 协议不变。

## Build and device evidence

- controller/agent 各 50 项单测通过，新增 5 项状态边界检查；双 Kotlin 编译与 Debug APK assembly 通过，复用先前验证的 FFI。
- controller APK SHA-256：6d597b3f9c697e02d1a7ae95e3d501d0226fb6a5327687a5ddb7bc66806b5004。
- Agent APK SHA-256：fbc01c120fcea61bdd2b07475264a2245dc2c224070138625cb765269ae3caf3；52,077,604 bytes，0.1.0-agent/code100，Debug。
- 真机 adb install -r 成功；随后只读流式读取已安装 base.apk，SHA-256 与该 Agent 构建产物一致。只证明本地同版本 Debug 覆盖安装；正式签名血缘、历史发行版升级与配置迁移仍未验收。
- 沿用用户本次可见共享测试授权，通过 Android 正常系统录屏对话框启动；没有操作 macOS 录屏权限。

## Runtime observations

25.758 秒资源采样内取得 22 个原生 Viewer 观测，累计 46 帧收到、46 帧提交显示层，窗口 visible/ready 均为 22/22，解码失败 0。首个 ready 观察为 1240.212 ms，仍是约一秒轮询的 warm 会话观察，不是精确首帧。采样期间存在其他本机构建/隔离服务工作；该短测只验更新包收流和界面状态，不用于 CPU、内存或编码性能比较。

设备 UI 通过仅保留白名单文案的 UI 树检查确认：

| 阶段 | 设备实际显示 |
|---|---|
| 共享中 | screen_capture: 本次屏幕录制已授权，正在共享画面（仅观看） |
| Viewer 退出后仍共享 | 当前会话观测（本机估算）；会话状态：画面共享中 · 等待观看端 |
| 点击 App 停止按钮后 | 上次会话观测（历史快照，不再更新）；会话状态：已停止 · 当前未共享 |

本次未留存画面、凭据或原始日志。临时设备 UI XML 读取后删除；仅状态文案进入证据。

## Cleanup and remaining acceptance

通过 App“停止屏幕共享”按钮结束，未 force-stop；确认 MediaProjection=null、MobileHostService 消失、Viewer 退出、临时配置删除。App 进程可以继续存在。这是当前 HUAWEI ROM 的显式停止证据，不扩展为系统撤权或其他 ROM 行为。

实际物理显示、端到端延迟、功耗、持续热状态均未测。task 2.2 与正式更新验收任务继续保持未完成。
