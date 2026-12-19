package io.github.kingsword09.screenbridge.model

/** Local observation only; none of these values prove remote display or end-to-end latency. */
data class MobileHostMetrics(
    val elapsedMs: Long = 0,
    val encodedFrames: Long = 0,
    /** Frame submissions for which the local host's send call returned success; not remote receipt/display. */
    val hostAcceptedFrames: Long = 0,
    val encodedBytes: Long = 0,
    val firstEncodedFrameMs: Long? = null,
    /** Session average: encodedFrames divided by elapsedMs, not an instantaneous encoder FPS window. */
    val encodedFps: Double = 0.0,
    /** Session average: encodedBytes divided by elapsedMs, not an instantaneous network bitrate window. */
    val encodedMbps: Double = 0.0,
    val processCpuPercent: Double? = null,
    val processMemoryMb: Double? = null,
    val batteryStartPercent: Int? = null,
    val batteryCurrentPercent: Int? = null,
) {
    val batteryChangePercentagePoints: Int?
        get() = if (batteryStartPercent != null && batteryCurrentPercent != null) {
            batteryCurrentPercent - batteryStartPercent
        } else null
}

/** Thread-safe accumulator fed by the encoder drain thread and a once-per-second sampler. */
internal class MobileHostMetricsRecorder(
    private val startedAtMs: Long,
    private val batteryStartPercent: Int?,
) {
    private var encodedFrames = 0L
    private var hostAcceptedFrames = 0L
    private var encodedBytes = 0L
    private var firstEncodedFrameMs: Long? = null
    private var latestElapsedMs = startedAtMs
    private var latestBatteryPercent: Int? = batteryStartPercent
    private var latestPssKb: Long? = null
    private var latestCpuPercent: Double? = null
    private var previousCpuTimeMs: Long? = null
    private var previousCpuSampleAtMs: Long? = null

    @Synchronized
    fun recordEncodedFrame(bytes: Int, hostAccepted: Boolean, atMs: Long) {
        latestElapsedMs = maxOf(latestElapsedMs, atMs)
        if (bytes <= 0) return
        if (firstEncodedFrameMs == null) firstEncodedFrameMs = (atMs - startedAtMs).coerceAtLeast(0)
        encodedFrames++
        encodedBytes += bytes
        if (hostAccepted) hostAcceptedFrames++
    }

    @Synchronized
    fun recordSystemSample(
        atMs: Long,
        processCpuTimeMs: Long,
        pssKb: Long,
        batteryPercent: Int?,
        processorCount: Int,
    ) {
        latestElapsedMs = maxOf(latestElapsedMs, atMs)
        latestPssKb = pssKb.takeIf { it > 0L }
        latestBatteryPercent = batteryPercent?.takeIf { it in 0..100 }

        val oldCpu = previousCpuTimeMs
        val oldAt = previousCpuSampleAtMs
        if (oldCpu != null && oldAt != null && atMs > oldAt) {
            latestCpuPercent = processCpuPercent(
                processCpuDeltaMs = processCpuTimeMs - oldCpu,
                elapsedDeltaMs = atMs - oldAt,
                processorCount = processorCount,
            )
        }
        previousCpuTimeMs = processCpuTimeMs
        previousCpuSampleAtMs = atMs
    }

    @Synchronized
    fun snapshot(atMs: Long = latestElapsedMs): MobileHostMetrics {
        val elapsedMs = (maxOf(atMs, latestElapsedMs) - startedAtMs).coerceAtLeast(0)
        val seconds = elapsedMs / 1000.0
        return MobileHostMetrics(
            elapsedMs = elapsedMs,
            encodedFrames = encodedFrames,
            hostAcceptedFrames = hostAcceptedFrames,
            encodedBytes = encodedBytes,
            firstEncodedFrameMs = firstEncodedFrameMs,
            encodedFps = if (seconds > 0) encodedFrames / seconds else 0.0,
            encodedMbps = if (seconds > 0) encodedBytes * 8.0 / seconds / 1_000_000.0 else 0.0,
            processCpuPercent = latestCpuPercent,
            processMemoryMb = latestPssKb?.div(1024.0),
            batteryStartPercent = batteryStartPercent,
            batteryCurrentPercent = latestBatteryPercent,
        )
    }

    companion object {
        internal fun processCpuPercent(processCpuDeltaMs: Long, elapsedDeltaMs: Long, processorCount: Int): Double? {
            if (elapsedDeltaMs <= 0 || processorCount <= 0) return null
            return (processCpuDeltaMs.coerceAtLeast(0) * 100.0 / (elapsedDeltaMs * processorCount))
                .coerceIn(0.0, 100.0)
        }
    }
}
