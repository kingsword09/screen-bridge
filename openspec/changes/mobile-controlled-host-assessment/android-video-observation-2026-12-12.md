# Android 视频原型设备观测

## Scope

2026-12-12，HUAWEI BKL-AL20（Android 10/API 29、8 核、1080×2160）向 Mac14,3（Apple M2）的真实 LAN Wi-Fi 会话。用户已明确同意本次可见共享测试；每次启动均走 Android 正常 MediaProjection 系统确认，未绕过权限。密码仅在本机内存中读取并经 viewer stdin 传递，配置使用临时目录；未保存屏幕、视频或原始会话日志。

这是有限时长的视频原型观测，不是持续负载、设备功耗或完整屏幕到屏幕延迟验收。Android 音频、输入、文件和剪贴板能力均保持关闭。

## Timing correction

旧实现把编码输出时的 hostNowUs 写入 capture_us，导致延迟漏掉编码阶段。此前约 0.73 ms 的区间均值只能解释为旧实现的“编码输出到收齐”参考，不能解释为屏幕采集或完整端到端延迟；该数字撤销作为采集延迟证据的用途。

修复后读取 MediaCodec BufferInfo.presentationTimeUs。AOSP VirtualDisplay 的 Surface 提交时间使用单调时钟，编码器保留其 PTS；用 System.nanoTime 夹住 native clock 读取，转换为 host 时钟。验证每个时间戳必须属于本会话、非零、不在未来、非倒退、不过期，校准跨度必须有界；失败明确停止，不伪造编码输出时间。

本机首次有效帧观测为 Surface 提交到编码输出 9.884 ms，校准不确定度 9 μs。这不是编码器独占耗时，也不包含提交前合成、用户操作或物理显示扫描。9 项时钟边界单测、3 项本机指标单测包含在 controller/agent 各 45 项通过的测试中；两个 Debug APK 构建通过。

KEY_FRAME_RATE 只是编码提示。旧观测出现过 51.1 fps 窗口，因此增加 API29 的 KEY_MAX_FPS_TO_ENCODER，在编码输入侧限制 30 fps；不在输出阶段丢弃依赖帧。以下一次运行的最高窗口低于 30，不能据此声称所有设备与持续场景都已验证上限。

## Corrected headless run

| 项目 | 观测与适用范围 |
|---|---|
| 视频协商 | H.264、800×1600、目标 30 fps / 4000 kbps；audio=false、clipboard=false |
| 资源采样时长 | 44.06 秒；headless 42 秒接收配置，连接与采样产生额外时长 |
| 统计窗口 | 41 个约 1 秒窗口；Agent 设置页与 4 次滚动，内容更新不连续 |
| 窗口 FPS | 均值 4.527，最高 26.1；不代表稳定运动内容的吞吐 |
| 窗口码率 | 均值 1.393 Mbit/s |
| Surface 提交到收齐 | 非空窗口均值的算术平均 22.395 ms；包含编码、传输与收齐，不是逐帧会话 p50/p95 |
| headless consumer 延迟最大值 | 100.22 ms；对应既有 latency_max_ms，即时间戳到 headless 出队，不能直接称为收齐阶段最大值 |
| RTT | 窗口均值 6.437 ms；跨端时钟依靠现有最低 RTT 同步估计，误差仍受网络不对称影响 |
| 丢帧 | 统计窗口报告 0；不等于物理显示无丢帧 |
| CPU | /proc/PID/stat 的 utime+stime 差，CLK_TCK=100，按 8 核归一化约 3.628% |
| 内存 | TOTAL PSS 93458→95868 KiB（约 91.3→93.6 MiB） |
| 电量/温度 | 100→100%，AC 供电，30→30°C；不能推导功耗 |
| 会话退出 | headless exit 0；测试结束 MediaProjection=null |

## Native viewer boundary

时间戳修复前的一次约 24 秒真机到原生 Mac viewer 观察中，22 个采样显示 window_visible=true、layer_ready_for_display=true，decoder_failures=0，最后累计收到 92 帧；第一条 ready 观察在 controller 创建后约 1204.6 ms，轮询间隔 1 秒。这证明该次解码与显示层接受了画面，不能代表精确首帧或已扫描到物理屏幕。

时间戳修复后最初的短 native 启动未取得有效采样；统一重建客户端后再次进行真实 LAN 复测，25.92 秒资源采样内取得 21 个约一秒的 viewer 观察：窗口可见、显示层 ready，收到帧累计 135，提交显示层累计 135，decoder_failures=0。第一次 ready 观察在 controller 创建后 1746.964 ms（轮询间隔一秒，不能作为精确首帧）。received_bytes_total=4202613；CPU 按八核归一化 3.501%，PSS 92594→97986 KiB，AC供电、电量100→100%、温度30→30°C。客户端由测试脚本终止（exit -15），随后 Agent 停止，MediaProjection=null。该次显示层已接收画面；displayed_frames 与 capture_to_display_ms 仍明确为 unmeasured，未将 layer ready 或 enqueue 计数当作物理呈现。

## Remaining acceptance

- 实际显示帧、逐帧解码/呈现、屏幕到屏幕延迟与 p50/p95 仍为 unmeasured，task 2.2 保持未完成。
- 供电状态下的电量百分比不能替代功耗；长时间热状态、其他 ROM 和持续动态内容仍待设备测试。
- API35 模拟器验证的系统撤权与后台/旋转生命周期见 tasks.md；不将其扩大为本 HUAWEI ROM 的系统撤权证据。
