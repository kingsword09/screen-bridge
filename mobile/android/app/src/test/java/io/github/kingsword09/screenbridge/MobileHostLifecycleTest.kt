package io.github.kingsword09.screenbridge

import io.github.kingsword09.screenbridge.model.MobileHostLifecycle
import io.github.kingsword09.screenbridge.model.MobileHostState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MobileHostLifecycleTest {
    @Test
    fun streamingBeginsOnlyAfterTheFirstFrameIsProduced() {
        assertEquals(MobileHostState.Streaming, MobileHostLifecycle.frameProduced(MobileHostState.Authorized))
        assertEquals(MobileHostState.Streaming, MobileHostLifecycle.frameProduced(MobileHostState.Starting))
        assertEquals(MobileHostState.Streaming, MobileHostLifecycle.frameProduced(MobileHostState.Streaming))
        assertEquals(MobileHostState.Stopped, MobileHostLifecycle.frameProduced(MobileHostState.Stopped))
    }

    @Test
    fun missingFirstFrameFailsOnlyAnUnstartedAuthorizedSession() {
        val beforeAuthorization = MobileHostLifecycle.firstFrameTimedOut(MobileHostState.Starting)
        assertEquals(MobileHostState.Stopped, beforeAuthorization.state)
        assertTrue(beforeAuthorization.error.orEmpty().contains("首帧"))

        val decision = MobileHostLifecycle.firstFrameTimedOut(MobileHostState.Authorized)
        assertEquals(MobileHostState.Stopped, decision.state)
        assertTrue(decision.error.orEmpty().contains("首帧"))

        val afterStreaming = MobileHostLifecycle.firstFrameTimedOut(MobileHostState.Streaming)
        assertEquals(MobileHostState.Streaming, afterStreaming.state)
        assertNull(afterStreaming.error)

        val afterExplicitStop = MobileHostLifecycle.firstFrameTimedOut(MobileHostState.Stopped)
        assertEquals(MobileHostState.Stopped, afterExplicitStop.state)
        assertNull(afterExplicitStop.error)
    }

    @Test
    fun deniedProjectionPermissionLeavesAgentStoppedWithActionableReason() {
        val decision = MobileHostLifecycle.permissionDenied()

        assertEquals(MobileHostState.Stopped, decision.state)
        assertTrue(decision.error.orEmpty().contains("未授予"))
    }

    @Test
    fun revokedProjectionStopsHostAndRequestsFreshAuthorization() {
        val decision = MobileHostLifecycle.projectionStopped(serviceStopping = false)

        assertEquals(MobileHostState.Stopped, decision.state)
        assertTrue(decision.error.orEmpty().contains("重新授权"))
    }

    @Test
    fun explicitServiceTeardownDoesNotReportProjectionRevocation() {
        val decision = MobileHostLifecycle.projectionStopped(serviceStopping = true)

        assertEquals(MobileHostState.Stopped, decision.state)
        assertNull(decision.error)
    }
}
