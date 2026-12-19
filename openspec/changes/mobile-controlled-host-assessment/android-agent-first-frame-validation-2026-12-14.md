# 2026-12-14 Android Agent 首帧状态门本机复核

本记录绑定 dirty HEAD `abc37f2`，只证明当前源码、Android Debug 本机构建/单测和 Rust localhost host 行为。未启动 Android App、MediaProjection、系统录屏权限、观看端或真实设备采集。

## 状态可信度与首帧门

当前 Android Agent 的 host 状态是进程内 `StateFlow`，不是写入磁盘的持久化 extension 快照。`onDestroy()` 显式写入 `Stopped`；系统杀死进程后新的进程以 `Stopped` 初始化。因此这条实现不存在旧 JSON 状态文件或 extension instance UUID 忽略路径，不应照搬 iOS App Group snapshot 修复。

检查发现 Agent 在 VirtualDisplay 与 encoder 初始化完成后、任何编码画面产生之前，便把状态设为 `Streaming`。这会让 capability/session 文案提前声称正在共享。当前改动为：

- 启动后保持 `Authorized`，直到 encoder 输出一个非空、未超过 v3 host 8 MiB 帧上限的 H.264 access unit 并将其交给 local host adapter，再转换为 `Streaming`。
- adapter 返回的“已被 host 接受”计数与状态分开。没有 viewer 时，Rust host 在 authenticated control/Hello 建立后仍保留最新帧历史，但在收到 UDP `U_HELLO` 前 `push_frame` 可返回 false；这不能说明编码/缓存失败，也不能说明远端已经收到或显示。
- 15 秒仍无首个有效 access unit 时停止本次捕获并显示可操作错误；正在关闭、已经进入 Streaming 或已停止的会话不再被 watchdog 覆盖。
- MediaProjection 撤权、encoder 失败、旋转重配失败路径先进入 shutting-down 门，再停止服务，避免异步 watchdog/encoder 回调覆写终态。

## 验证

| 检查 | 结果 | 证据范围 |
|---|---|---|
| Android lifecycle 单测 | Controller 54/54、Agent 54/54，零失败/错误/跳过 | 当前 dirty 源码；XML 结果绑定在 [JSON](android-agent-first-frame-validation-2026-12-14.json)。 |
| `tools/build-android.sh` | 成功 | FFI ABI、双 flavor Debug APK、Gradle strict dependency verification、manifest 权限边界、APK/native 库清单与 source mapping 均通过。Android Controller/Agent APK SHA-256 分别为 `f1564f6ce70bfb10328df3905f5bb6f1412b095efa9c2329415d0bbae8a365f0` / `b221311a22a5ac0ae8cc5e08c96eeaf3035e219f79a5d2f74d76da6003d41d4e`。 |
| Rust `screenbridge-mobile-ffi` | 17/17 通过 | 新增 localhost 回归验证：建立本地 v3 Controller control/Hello 但不发 UDP `U_HELLO`；第一帧 API 返回 false，同时该 H.264 fixture 已进入有界历史缓存，证明“尚未送达 viewer”与“没有本地产生/排队帧”可区分。此为 synthetic access unit，不是 Android codec 或实机显示证据。 |
| ADB/设备操作 | 未执行 | 不安装、不启动设备、不申请权限或采集新媒体。历史 180.802 秒结果仍绑定旧 Agent APK SHA，不转移到本次构建。 |

仍未测：HUAWEI/API29 当前 APK 的真实首帧、viewer 实收/显示、精确端到端/物理显示延迟、30 分钟热稳定、Release 签名升级。OpenSpec mobile-host 2.2 继续 pending；本机 fixture 与构建不能代替这些真机条件。
