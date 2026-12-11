package io.github.kingsword09.screenbridge

import io.github.kingsword09.screenbridge.model.MobileHostLifecycle
import io.github.kingsword09.screenbridge.model.MobileHostState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MobileHostLifecycleTest {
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
