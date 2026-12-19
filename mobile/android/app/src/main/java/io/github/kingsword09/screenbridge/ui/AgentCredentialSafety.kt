package io.github.kingsword09.screenbridge.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Build

internal object AgentCredentialSafety {
    const val PASSWORD_CLIP_LABEL = "ScreenBridge Agent control password"

    fun passwordLabel(password: String, reveal: Boolean): String = when {
        password.isEmpty() -> "控制密码正在生成…"
        reveal -> password
        else -> "••••••••••••"
    }

    fun isCurrentCredentialClipboard(label: String?, text: String?, password: String): Boolean =
        password.isNotEmpty() && label == PASSWORD_CLIP_LABEL && text == password

    /** Clear only the exact credential clip ScreenBridge Agent created; preserve all other clipboard data. */
    fun clearMatchingClipboard(context: Context, password: String) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) return
        val clipboard = context.getSystemService(ClipboardManager::class.java) ?: return
        val clip = clipboard.primaryClip ?: return
        if (clip.itemCount != 1) return
        val label = clip.description.label?.toString()
        val text = clip.getItemAt(0).text?.toString()
        if (isCurrentCredentialClipboard(label, text, password)) {
            clipboard.clearPrimaryClip()
        }
    }

    fun credentialClip(password: String): ClipData = ClipData.newPlainText(PASSWORD_CLIP_LABEL, password)
}
