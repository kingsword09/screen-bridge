package io.github.kingsword09.screenbridge

import io.github.kingsword09.screenbridge.ui.AgentCredentialSafety
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AgentCredentialSafetyTest {
    @Test
    fun credentialIsMaskedByDefaultAndOnlyRevealedOnExplicitRequest() {
        val credential = "test-agent-credential"
        val masked = AgentCredentialSafety.passwordLabel(credential, reveal = false)
        assertEquals("••••••••••••", masked)
        assertFalse(masked.contains(credential))
        assertEquals(credential, AgentCredentialSafety.passwordLabel(credential, reveal = true))
        assertEquals("控制密码正在生成…", AgentCredentialSafety.passwordLabel("", reveal = false))
    }

    @Test
    fun onlyTheExactCurrentAgentCredentialClipboardIsEligibleForClearing() {
        val credential = "test-agent-credential"
        assertTrue(AgentCredentialSafety.isCurrentCredentialClipboard(
            AgentCredentialSafety.PASSWORD_CLIP_LABEL, credential, credential,
        ))
        assertFalse(AgentCredentialSafety.isCurrentCredentialClipboard(
            "Other app", credential, credential,
        ))
        assertFalse(AgentCredentialSafety.isCurrentCredentialClipboard(
            AgentCredentialSafety.PASSWORD_CLIP_LABEL, "stale-credential", credential,
        ))
        assertFalse(AgentCredentialSafety.isCurrentCredentialClipboard(
            AgentCredentialSafety.PASSWORD_CLIP_LABEL, credential, "",
        ))
    }
}
