package io.github.kingsword09.screenbridge.model

/** State/error produced when Android declines or ends the user's screen-capture authorization. */
internal data class MobileHostLifecycleDecision(
    val state: MobileHostState,
    val error: String?,
)

internal object MobileHostLifecycle {
    fun permissionDenied() = MobileHostLifecycleDecision(
        state = MobileHostState.Stopped,
        error = "未授予系统屏幕录制权限；Android Agent 保持停止状态。",
    )

    fun projectionStopped(serviceStopping: Boolean) = MobileHostLifecycleDecision(
        state = MobileHostState.Stopped,
        error = if (serviceStopping) null else "系统已停止屏幕录制；请重新授权后再开始共享。",
    )
}
