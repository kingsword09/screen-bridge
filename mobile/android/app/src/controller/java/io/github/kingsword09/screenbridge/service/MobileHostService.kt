package io.github.kingsword09.screenbridge.service

import android.content.Context
import android.content.Intent
import io.github.kingsword09.screenbridge.model.MobileHostMetrics
import io.github.kingsword09.screenbridge.model.MobileHostState
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Controller edition stub: host capture code and its manifest permissions are flavor-isolated. */
object MobileHostService {
    private val _state = MutableStateFlow(MobileHostState.Stopped)
    val state: StateFlow<MobileHostState> = _state.asStateFlow()
    private val _error = MutableStateFlow<String?>(null)
    val error: StateFlow<String?> = _error.asStateFlow()
    val metrics: StateFlow<MobileHostMetrics> = MutableStateFlow(MobileHostMetrics()).asStateFlow()

    fun start(context: Context, resultCode: Int, data: Intent, password: String, port: Int = 47800) = Unit
    fun reportPermissionDenied() {
        _error.value = "当前 Android controller 安装包不包含被控端能力。"
        _state.value = MobileHostState.Stopped
    }
    fun stop(context: Context) = Unit
    fun hasViewer(): Boolean = false
    fun localIpv4Addresses(): List<String> = emptyList()
}
