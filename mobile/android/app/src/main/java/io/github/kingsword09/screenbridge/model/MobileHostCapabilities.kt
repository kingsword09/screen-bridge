package io.github.kingsword09.screenbridge.model

import android.content.Context
import android.media.projection.MediaProjectionManager
import android.os.Build
import io.github.kingsword09.screenbridge.BuildConfig
import org.json.JSONObject

/** Streaming means at least one encoded access unit was offered to the local v3 host adapter.
 * It does not mean a viewer has connected or physically displayed a frame; those are separate
 * hostAcceptedFrames and remote-display observations.
 */
enum class MobileHostState(val id: String) {
    Starting("starting"),
    Authorized("authorized"),
    Streaming("streaming"),
    InputUnavailable("input_unavailable"),
    Stopped("stopped");

    companion object {
        fun fromId(id: String?): MobileHostState = entries.firstOrNull { it.id == id } ?: Stopped
    }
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
            val isAgent = BuildConfig.FLAVOR == "agent"
            val projection = if (isAgent) context.getSystemService(MediaProjectionManager::class.java) else null
            val capture = if (!isAgent) {
                MobileHostCapability("screen_capture", MobileHostAvailability.Unsupported, "当前是纯控制端版本，不包含屏幕采集权限或被控服务")
            } else if (projection == null) {
                MobileHostCapability("screen_capture", MobileHostAvailability.Unsupported, "系统没有 MediaProjection")
            } else {
                MobileHostCapability("screen_capture", MobileHostAvailability.RequiresPermission, "需要用户确认屏幕录制", "授权屏幕录制")
            }
            val audio = MobileHostCapability(
                "audio_capture",
                MobileHostAvailability.Unsupported,
                "当前实验只验证视频采集；系统音频回采需要 RECORD_AUDIO 授权且受音频来源策略限制",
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
                capabilities = listOf(capture) + inputCapabilities(isAgent) + listOf(audio, background),
                limitation = if (isAgent) "当前是可并装的实验被控端版本。录屏会显示系统隐私提示；触控需另行实现并显式授权 Accessibility 服务，通用硬件键盘注入不可用，也不保证锁屏或后台持续运行。" else "当前控制端版本不包含被控采集或输入权限；使用独立的 Agent 版本做屏幕共享评估。",
            )
        }

        fun inputCapabilities(isAgent: Boolean): List<MobileHostCapability> = listOf(
            MobileHostCapability(
                "remote_touch",
                MobileHostAvailability.Unsupported,
                if (isAgent) "Agent 版本当前未集成 AccessibilityService；外部参考表明显式授权后可做手势派发，需另行实现并审核" else "Controller 版本不包含 AccessibilityService",
            ),
            MobileHostCapability(
                "remote_keyboard",
                MobileHostAvailability.Unsupported,
                if (isAgent) "普通非 root Android 不提供通用硬件键盘注入；系统导航和输入框文本需单独定义能力" else "Controller 版本不包含被控输入服务",
            ),
        )
    }
}
