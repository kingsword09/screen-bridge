package io.github.kingsword09.screenbridge.service

import android.content.Context
import android.content.Intent
import io.github.kingsword09.screenbridge.model.MobileHostState
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Controller edition stub: host capture code and its manifest permissions are flavor-isolated. */
object MobileHostService {
    private val _state = MutableStateFlow(MobileHostState.Stopped)
    val state: StateFlow<MobileHostState> = _state.asStateFlow()

    fun start(context: Context, resultCode: Int, data: Intent, password: String, port: Int = 47800) = Unit
    fun stop(context: Context) = Unit
    fun hasViewer(): Boolean = false
    fun localIpv4Addresses(): List<String> = emptyList()
}
