package io.github.kingsword09.screenbridge.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.hardware.display.DisplayManager
import android.media.ImageReader
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.IBinder
import android.util.DisplayMetrics
import android.view.WindowManager
import androidx.core.content.ContextCompat
import io.github.kingsword09.screenbridge.R
import io.github.kingsword09.screenbridge.model.MobileHostState
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import android.os.Handler
import android.os.Looper

/**
 * Minimal, explicitly authorized MediaProjection host probe. It owns the Android lifecycle and
 * a capture surface, but deliberately stops before encoding or accepting remote input; those are
 * separate capabilities in the assessment.
 */
class MobileHostService : Service() {
    private var projection: MediaProjection? = null
    private var virtualDisplay: android.hardware.display.VirtualDisplay? = null
    private var reader: ImageReader? = null
    private val mainHandler = Handler(Looper.getMainLooper())

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopSelf()
            return START_NOT_STICKY
        }
        val resultCode = intent?.getIntExtra(EXTRA_RESULT_CODE, Int.MIN_VALUE) ?: Int.MIN_VALUE
        @Suppress("DEPRECATION")
        val resultData = intent?.getParcelableExtra<Intent>(EXTRA_RESULT_DATA)
        if (resultCode == Int.MIN_VALUE || resultData == null) {
            updateState(MobileHostState.Stopped)
            stopSelf()
            return START_NOT_STICKY
        }
        updateState(MobileHostState.Starting)
        startForeground(NOTIFICATION_ID, notification())
        val manager = getSystemService(MediaProjectionManager::class.java)
        projection = manager.getMediaProjection(resultCode, resultData)
        projection?.registerCallback(object : MediaProjection.Callback() {
            override fun onStop() {
                updateState(MobileHostState.Stopped)
                stopSelf()
            }
        }, null)
        val metrics = DisplayMetrics()
        @Suppress("DEPRECATION")
        (getSystemService(WINDOW_SERVICE) as WindowManager).defaultDisplay.getRealMetrics(metrics)
        val width = metrics.widthPixels.coerceAtLeast(320)
        val height = metrics.heightPixels.coerceAtLeast(240)
        reader = ImageReader.newInstance(width, height, android.graphics.PixelFormat.RGBA_8888, 2).also { imageReader ->
            imageReader.setOnImageAvailableListener({ source ->
                // Drain frames to validate lifecycle and surface delivery; encoding is a later change.
                source.acquireLatestImage()?.close()
            }, mainHandler)
            virtualDisplay = projection?.createVirtualDisplay(
                "ScreenBridge mobile host probe",
                width,
                height,
                metrics.densityDpi,
                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
                imageReader.surface,
                null,
                null,
            )
        }
        if (projection == null || virtualDisplay == null) {
            updateState(MobileHostState.Stopped)
            stopSelf()
        } else {
            updateState(MobileHostState.Streaming)
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        virtualDisplay?.release()
        reader?.close()
        projection?.stop()
        virtualDisplay = null
        reader = null
        projection = null
        updateState(MobileHostState.Stopped)
        super.onDestroy()
    }

    private fun notification(): Notification {
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel(CHANNEL_ID, "ScreenBridge 被控端", NotificationManager.IMPORTANCE_LOW))
        return Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_session)
            .setContentTitle("ScreenBridge 屏幕共享")
            .setContentText("系统正在显示屏幕录制提示；当前仅验证采集生命周期")
            .setOngoing(true)
            .build()
    }

    private fun updateState(next: MobileHostState) {
        _state.value = next
    }

    companion object {
        private const val CHANNEL_ID = "screenbridge_mobile_host"
        private const val NOTIFICATION_ID = 1002
        private const val EXTRA_RESULT_CODE = "result_code"
        private const val EXTRA_RESULT_DATA = "result_data"
        private const val ACTION_STOP = "io.github.kingsword09.screenbridge.STOP_MOBILE_HOST"
        private val _state = MutableStateFlow(MobileHostState.Stopped)
        val state: StateFlow<MobileHostState> = _state.asStateFlow()

        fun start(context: Context, resultCode: Int, data: Intent) {
            val intent = Intent(context, MobileHostService::class.java)
                .putExtra(EXTRA_RESULT_CODE, resultCode)
                .putExtra(EXTRA_RESULT_DATA, data)
            ContextCompat.startForegroundService(context, intent)
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, MobileHostService::class.java).setAction(ACTION_STOP))
        }
    }
}
