package io.github.kingsword09.screenbridge.model

import android.content.Context
import android.content.pm.PackageManager
import android.media.projection.MediaProjectionManager
import android.os.Build
import org.json.JSONObject

enum class MobileHostState(val id: String) {
    Starting("starting"),
    Authorized("authorized"),
    Streaming("streaming"),
    InputUnavailable("input_unavailable"),
    Stopped("stopped"),
}

enum class MobileHostAvailability(val id: String) {
    Available("available"),
    RequiresPermission("requires_permission"),
    Unsupported("unsupported"),
}

data class MobileHostCapability(
    val id: String,
    val availability: MobileHostAvailability,
    val reason: String,
    val action: String? = null,
) {
    fun toJson(): JSONObject = JSONObject().apply {
        put("id", id)
        put("availability", availability.id)
        put("reason", reason)
        if (action != null) put("action", action)
    }
}

data class MobileHostCapabilities(
    val platform: String,
    val osVersion: String,
    val state: MobileHostState,
    val capabilities: List<MobileHostCapability>,
    val limitation: String,
) {
    fun toJson(): JSONObject = JSONObject().apply {
        put("platform", platform)
        put("os_version", osVersion)
        put("state", state.id)
        put("limitation", limitation)
        put("capabilities", org.json.JSONArray().apply { capabilities.forEach { put(it.toJson()) } })
    }

    companion object {
        fun probe(context: Context): MobileHostCapabilities {
            val projection = context.getSystemService(MediaProjectionManager::class.java)
            val capture = if (projection == null) {
                MobileHostCapability("screen_capture", MobileHostAvailability.Unsupported, "系统没有 MediaProjection")
            } else {
                MobileHostCapability("screen_capture", MobileHostAvailability.RequiresPermission, "需要用户确认屏幕录制", "授权屏幕录制")
            }
            val input = MobileHostCapability(
                "remote_input",
                MobileHostAvailability.Unsupported,
                "通用远程触控和键盘注入需要受支持的系统服务；当前版本不自动启用 AccessibilityService",
            )
            val audio = MobileHostCapability(
                "audio_capture",
                if (Build.VERSION.SDK_INT >= 29) MobileHostAvailability.RequiresPermission else MobileHostAvailability.Unsupported,
                if (Build.VERSION.SDK_INT >= 29) "需要单独验证系统音频采集和用户授权" else "系统版本不满足实验要求",
            )
            val background = MobileHostCapability(
                "background_session",
                if (Build.VERSION.SDK_INT >= 29) MobileHostAvailability.Available else MobileHostAvailability.RequiresPermission,
                "仅能通过用户可见的前台服务维持，系统仍可终止会话",
            )
            return MobileHostCapabilities(
                platform = "android",
                osVersion = Build.VERSION.RELEASE ?: Build.VERSION.SDK_INT.toString(),
                state = MobileHostState.Stopped,
                capabilities = listOf(capture, input, audio, background),
                limitation = "录屏会显示系统隐私提示；当前评估不提供完整远程输入，也不保证锁屏或后台持续运行。",
            )
        }
    }
}
