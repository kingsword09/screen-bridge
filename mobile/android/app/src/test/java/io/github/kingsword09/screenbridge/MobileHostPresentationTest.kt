package io.github.kingsword09.screenbridge

import io.github.kingsword09.screenbridge.model.MobileHostAvailability
import io.github.kingsword09.screenbridge.model.MobileHostCapability
import io.github.kingsword09.screenbridge.model.MobileHostLifecycle
import io.github.kingsword09.screenbridge.model.MobileHostMetrics
import io.github.kingsword09.screenbridge.model.MobileHostPresentation
import io.github.kingsword09.screenbridge.model.MobileHostState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class MobileHostPresentationTest {
    private val capture = MobileHostCapability(
        "screen_capture", MobileHostAvailability.RequiresPermission, "需要用户确认屏幕录制", "授权屏幕录制",
    )

    @Test
    fun startingDoesNotClaimAnAuthorizedOrActiveScreenShare() {
        val presented = MobileHostPresentation.capability(capture, MobileHostState.Starting, true)
        assertEquals(MobileHostAvailability.RequiresPermission, presented.availability)
        assertTrue(presented.reason.contains("正在启动"))
        assertFalse(presented.reason.contains("已授权"))
        assertNull(presented.action)
        assertFalse(MobileHostPresentation.sessionLabel(MobileHostState.Starting, true).contains("已连接"))
    }

    @Test
    fun currentAuthorizationAndStreamingReplaceTheStaticPermissionPrompt() {
        for ((state, reason) in listOf(
            MobileHostState.Authorized to "正在准备",
            MobileHostState.Streaming to "正在共享画面",
        )) {
            val presented = MobileHostPresentation.capability(capture, state, true)
            assertEquals(MobileHostAvailability.Available, presented.availability)
            assertTrue(presented.reason.contains("本次屏幕录制已授权"))
            assertTrue(presented.reason.contains(reason))
            assertNull(presented.action)
        }
        assertTrue(MobileHostPresentation.sessionLabel(MobileHostState.Streaming, false).contains("等待观看端"))
        assertTrue(MobileHostPresentation.sessionLabel(MobileHostState.Streaming, true).contains("观看端已连接"))
    }

    @Test
    fun stoppedAndDeniedSessionsDoNotReuseAuthorizationOrStaleViewerStatus() {
        val denied = MobileHostLifecycle.permissionDenied()
        val presented = MobileHostPresentation.capability(capture, denied.state, true)
        assertEquals(MobileHostAvailability.RequiresPermission, presented.availability)
        assertTrue(presented.reason.contains("当前未共享"))
        assertTrue(presented.reason.contains("新会话需要系统确认"))
        assertEquals(capture.action, presented.action)
        assertTrue(denied.error.orEmpty().contains("未授予"))
        assertEquals("已停止 · 当前未共享", MobileHostPresentation.sessionLabel(MobileHostState.Stopped, true))
    }

    @Test
    fun unsupportedAndControllerCapabilitiesNeverGetPromotedBySessionState() {
        val unsupported = capture.copy(availability = MobileHostAvailability.Unsupported, reason = "不支持")
        val touch = capture.copy(id = "remote_touch", availability = MobileHostAvailability.Unsupported)
        for ((probed, agent) in listOf(unsupported to true, capture to false, touch to true)) {
            assertSame(probed, MobileHostPresentation.capability(probed, MobileHostState.Streaming, agent))
        }
        assertEquals(MobileHostAvailability.RequiresPermission,
            MobileHostPresentation.capability(capture, MobileHostState.InputUnavailable, true).availability)
    }

    @Test
    fun stoppedMetricsAreExplicitlyHistoricalButNeverMutated() {
        val last = MobileHostMetrics(elapsedMs = 12_000, encodedFrames = 80, encodedFps = 6.7)
        assertTrue(MobileHostPresentation.metricsTitle(MobileHostState.Stopped, last).contains("历史快照"))
        assertTrue(MobileHostPresentation.metricsTitle(MobileHostState.Streaming, last).contains("当前会话"))
        assertTrue(MobileHostPresentation.metricsTitle(MobileHostState.Stopped, MobileHostMetrics()).contains("尚无会话数据"))
        assertEquals(80L, last.encodedFrames)
        assertEquals(6.7, last.encodedFps, 0.0)
    }

    @Test
    fun encodedRatesAreLabeledAsSessionAveragesAndDoNotClaimRemotePresentation() {
        val noFrames = MobileHostPresentation.metricsSummary(MobileHostMetrics())
        assertTrue(noFrames.contains("尚无编码帧"))

        val measured = MobileHostPresentation.metricsSummary(
            MobileHostMetrics(
                elapsedMs = 10_000,
                encodedFrames = 200,
                hostAcceptedFrames = 90,
                encodedFps = 20.0,
                encodedMbps = 3.5,
            ),
        )
        assertTrue(measured.contains("会话累计平均"))
        assertTrue(measured.contains("200 帧 / 10.0 秒"))
        assertTrue(measured.contains("v3 host 返回发送成功 90 次"))
        assertTrue(measured.contains("不代表远端收到或显示"))
    }
}
