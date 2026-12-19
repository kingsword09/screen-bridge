# 2026-12-14 Android Agent 指标文案与语义复核

绑定当前 dirty worktree HEAD `abc37f2`。此前 Settings 页面把整个会话的累计编码帧/字节除以累计 elapsed time，但仅标为 `fps` / `Mbit/s`，容易被读成实时窗口帧率和当前网络码率；同时 “v3 host 接受”容易被误解为 viewer 已收到或显示。

本轮将设置页明确标为“会话累计平均”，零样本显示“尚无编码帧”，并写明 host 发送 API 返回成功不证明远端接收/显示。Metrics model 为这些聚合字段补充语义注释。既有 `firstEncodedFrameMs` 继续表述为本地 session start 到首个 encoder output；CPU 是采样区间按处理器数归一化的本机进程值；电量端点百分比不是功耗/能量数据。

Controller 与 Agent 各 55 项 unit tests 均为 0 failures/errors/skipped；同一构建链的 `tools/build-android.sh` 成功。当前 Debug APK SHA-256、相关源 SHA-256 和 Gradle XML 汇总见[结构化记录](android-agent-metrics-semantics-2026-12-14.json)。这次只修正文案和指标解释，没有设备运行、MediaProjection、viewer 收帧、4K/高帧率、端到端延迟或功耗新测量；OpenSpec mobile-host 2.2 仍保持 pending。
