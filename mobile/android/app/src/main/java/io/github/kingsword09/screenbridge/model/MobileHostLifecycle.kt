package io.github.kingsword09.screenbridge.model

/** State/error produced when Android declines or ends the user's screen-capture authorization. */
internal data class MobileHostLifecycleDecision(
    val state: MobileHostState,
    val error: String?,
)

internal object MobileHostLifecycle {
    fun frameProduced(current: MobileHostState): MobileHostState = when (current) {
        MobileHostState.Authorized, MobileHostState.Starting -> MobileHostState.Streaming
        else -> current
    }

    fun firstFrameTimedOut(current: MobileHostState) = when (current) {
        MobileHostState.Starting, MobileHostState.Authorized -> MobileHostLifecycleDecision(
            state = MobileHostState.Stopped,
            error = "已获得屏幕录制授权，但编码器未能在限定时间内提交首帧；共享已停止，请重试。",
        )
        else -> MobileHostLifecycleDecision(state = current, error = null)
    }

    fun permissionDenied() = MobileHostLifecycleDecision(
        state = MobileHostState.Stopped,
        error = "未授予系统屏幕录制权限；Android Agent 保持停止状态。",
    )

    fun projectionStopped(serviceStopping: Boolean) = MobileHostLifecycleDecision(
        state = MobileHostState.Stopped,
        error = if (serviceStopping) null else "系统已停止屏幕录制；请重新授权后再开始共享。",
    )
}
