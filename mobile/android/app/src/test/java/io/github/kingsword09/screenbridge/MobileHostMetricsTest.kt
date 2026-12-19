package io.github.kingsword09.screenbridge

import io.github.kingsword09.screenbridge.model.MobileHostMetricsRecorder
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class MobileHostMetricsTest {
    @Test
    fun countsLocalEncodedFramesAndDistinguishesHostAcceptance() {
        val metrics = MobileHostMetricsRecorder(startedAtMs = 1_000, batteryStartPercent = 87)
        metrics.recordEncodedFrame(bytes = 100_000, hostAccepted = true, atMs = 1_100)
        metrics.recordEncodedFrame(bytes = 50_000, hostAccepted = false, atMs = 1_600)

        val snapshot = metrics.snapshot(atMs = 2_000)
        assertEquals(100L, snapshot.firstEncodedFrameMs)
        assertEquals(2L, snapshot.encodedFrames)
        assertEquals(1L, snapshot.hostAcceptedFrames)
        assertEquals(2.0, snapshot.encodedFps, 0.0001)
        assertEquals(1.2, snapshot.encodedMbps, 0.0001)
        assertEquals(87, snapshot.batteryStartPercent)
    }

    @Test
    fun processCpuIsNormalizedAcrossCoresAndBatteryDeltaIsOnlyPercentagePoints() {
        val metrics = MobileHostMetricsRecorder(startedAtMs = 0, batteryStartPercent = 87)
        metrics.recordSystemSample(atMs = 1_000, processCpuTimeMs = 0, pssKb = 10_240L, batteryPercent = 87, processorCount = 4)
        metrics.recordSystemSample(atMs = 2_000, processCpuTimeMs = 1_000, pssKb = 12_288L, batteryPercent = 86, processorCount = 4)

        val snapshot = metrics.snapshot()
        assertEquals(25.0, snapshot.processCpuPercent!!, 0.0001)
        assertEquals(12.0, snapshot.processMemoryMb!!, 0.0001)
        assertEquals(-1, snapshot.batteryChangePercentagePoints)
        assertNull(MobileHostMetricsRecorder.processCpuPercent(10, 0, 4))
        assertNull(MobileHostMetricsRecorder.processCpuPercent(10, 100, 0))
    }

    @Test
    fun missingBatteryAndFirstFrameRemainExplicitlyUnavailable() {
        val metrics = MobileHostMetricsRecorder(startedAtMs = 5_000, batteryStartPercent = null)
        metrics.recordSystemSample(atMs = 6_000, processCpuTimeMs = 10, pssKb = 0L, batteryPercent = null, processorCount = 1)
        val snapshot = metrics.snapshot()

        assertNull(snapshot.firstEncodedFrameMs)
        assertNull(snapshot.processCpuPercent)
        assertNull(snapshot.processMemoryMb)
        assertNull(snapshot.batteryStartPercent)
        assertNull(snapshot.batteryCurrentPercent)
        assertNull(snapshot.batteryChangePercentagePoints)
    }
}
