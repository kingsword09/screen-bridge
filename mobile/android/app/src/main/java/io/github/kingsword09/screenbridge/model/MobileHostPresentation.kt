package io.github.kingsword09.screenbridge.model

import java.util.Locale

/** UI wording derived from this service's current session, never from a persistent permission. */
internal object MobileHostPresentation {
    fun capability(
        probed: MobileHostCapability,
        state: MobileHostState,
        agentEdition: Boolean,
    ): MobileHostCapability {
        // An active service must not promote unsupported capture or unrelated input/audio probes.
        if (!agentEdition || probed.id != "screen_capture" ||
            probed.availability == MobileHostAvailability.Unsupported
        ) return probed

        val (availability, reason) = when (state) {
            MobileHostState.Starting -> MobileHostAvailability.RequiresPermission to
                "正在启动本次屏幕共享，等待授权结果与采集初始化"
            MobileHostState.Authorized -> MobileHostAvailability.Available to
                "本次屏幕录制已授权，正在准备画面共享"
            MobileHostState.Streaming -> MobileHostAvailability.Available to
                "本次屏幕录制已授权，正在共享画面（仅观看）"
            MobileHostState.InputUnavailable -> MobileHostAvailability.RequiresPermission to
                "远程输入不可用；当前屏幕共享状态尚未确认"
            MobileHostState.Stopped -> MobileHostAvailability.RequiresPermission to
                "当前未共享；启动新会话需要系统确认屏幕录制"
        }
        return probed.copy(
            availability = availability,
            reason = reason,
            action = if (state == MobileHostState.Stopped) probed.action else null,
        )
    }

    fun sessionLabel(state: MobileHostState, viewerConnected: Boolean): String = when (state) {
        MobileHostState.Starting -> "正在启动屏幕共享"
        MobileHostState.Authorized -> "本次已授权 · 正在准备共享"
        MobileHostState.Streaming -> if (viewerConnected) {
            "画面共享中 · 观看端已连接"
        } else {
            "画面共享中 · 等待观看端"
        }
        MobileHostState.InputUnavailable -> "远程输入不可用 · 屏幕共享状态未确认"
        MobileHostState.Stopped -> "已停止 · 当前未共享"
    }

    fun metricsTitle(state: MobileHostState, metrics: MobileHostMetrics): String = when {
        state == MobileHostState.Stopped && (metrics.elapsedMs > 0 || metrics.encodedFrames > 0) ->
            "上次会话观测（历史快照，不再更新）"
        state == MobileHostState.Stopped -> "实验观测（尚无会话数据）"
        else -> "当前会话观测（本机估算）"
    }

    fun metricsSummary(metrics: MobileHostMetrics): String {
        if (metrics.elapsedMs <= 0L || metrics.encodedFrames <= 0L) {
            return "本地 H.264：尚无编码帧"
        }
        return String.format(
            Locale.ROOT,
            "本地 H.264 会话累计平均：%d 帧 / %.1f 秒 · %.1f fps · %.2f Mbit/s；v3 host 返回发送成功 %d 次（不代表远端收到或显示）",
            metrics.encodedFrames,
            metrics.elapsedMs / 1_000.0,
            metrics.encodedFps,
            metrics.encodedMbps,
            metrics.hostAcceptedFrames,
        )
    }
}
