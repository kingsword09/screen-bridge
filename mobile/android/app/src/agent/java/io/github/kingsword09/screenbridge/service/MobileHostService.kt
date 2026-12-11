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
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.Process
import android.util.DisplayMetrics
import android.view.WindowManager
import android.content.pm.ServiceInfo
import androidx.core.content.ContextCompat
import io.github.kingsword09.screenbridge.R
import io.github.kingsword09.screenbridge.model.MobileHostState
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Minimal, explicitly authorized MediaProjection host probe. It owns the Android lifecycle and
 * a capture surface, but deliberately stops before encoding or accepting remote input; those are
 * separate capabilities in the assessment.
 */
class MobileHostService : Service() {
    private var projection: MediaProjection? = null
    private var virtualDisplay: android.hardware.display.VirtualDisplay? = null
    private var reader: ImageReader? = null
    private var captureThread: HandlerThread? = null
    private var captureHandler: Handler? = null
    private var displayManager: DisplayManager? = null
    private var displayListener: DisplayManager.DisplayListener? = null
    private var captureWidth = 0
    private var captureHeight = 0
    private var captureDpi = 0

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val resultCode = intent?.getIntExtra(EXTRA_RESULT_CODE, Int.MIN_VALUE) ?: Int.MIN_VALUE
        @Suppress("DEPRECATION")
        val resultData = intent?.getParcelableExtra<Intent>(EXTRA_RESULT_DATA)
        if (resultCode == Int.MIN_VALUE || resultData == null) {
            updateState(MobileHostState.Stopped)
            stopSelf()
            return START_NOT_STICKY
        }
        updateState(MobileHostState.Starting)
        try {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                startForeground(
                    NOTIFICATION_ID,
                    notification(),
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION,
                )
            } else {
                startForeground(NOTIFICATION_ID, notification())
            }
            val manager = getSystemService(MediaProjectionManager::class.java)
                ?: error("MediaProjectionManager is unavailable")
            val capture = manager.getMediaProjection(resultCode, resultData)
                ?: error("MediaProjection authorization was not granted")
            projection = capture
            val thread = HandlerThread("screenbridge-mobile-capture", Process.THREAD_PRIORITY_DISPLAY).apply { start() }
            captureThread = thread
            val handler = Handler(thread.looper)
            captureHandler = handler
            capture.registerCallback(object : MediaProjection.Callback() {
                override fun onStop() {
                    updateState(MobileHostState.Stopped)
                    stopSelf()
                }
            }, handler)
            updateState(MobileHostState.Authorized)
            val metrics = currentDisplayMetrics()
            val (width, height) = fitCaptureSize(metrics.widthPixels, metrics.heightPixels)
            captureWidth = width
            captureHeight = height
            captureDpi = metrics.densityDpi
            val imageReader = newImageReader(width, height, handler)
            reader = imageReader
            virtualDisplay = capture.createVirtualDisplay(
                "ScreenBridge mobile host probe",
                width,
                height,
                captureDpi,
                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
                imageReader.surface,
                null,
                handler,
            ) ?: error("VirtualDisplay creation failed")
            displayManager = getSystemService(DisplayManager::class.java)
            displayListener = object : DisplayManager.DisplayListener {
                override fun onDisplayAdded(displayId: Int) = Unit
                override fun onDisplayRemoved(displayId: Int) = Unit
                override fun onDisplayChanged(displayId: Int) {
                    if (displayId == android.view.Display.DEFAULT_DISPLAY) resizeCaptureForRotation()
                }
            }.also { displayManager?.registerDisplayListener(it, handler) }
            updateState(MobileHostState.Streaming)
        } catch (error: Throwable) {
            updateState(MobileHostState.Stopped)
            stopSelf()
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        displayListener?.let { listener -> displayManager?.unregisterDisplayListener(listener) }
        virtualDisplay?.release()
        reader?.close()
        projection?.stop()
        stopForeground(STOP_FOREGROUND_REMOVE)
        captureThread?.quitSafely()
        virtualDisplay = null
        reader = null
        projection = null
        captureHandler = null
        captureThread = null
        displayListener = null
        displayManager = null
        captureWidth = 0
        captureHeight = 0
        captureDpi = 0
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

    private fun fitCaptureSize(width: Int, height: Int): Pair<Int, Int> {
        val longEdge = maxOf(width, height).coerceAtLeast(320)
        val shortEdge = minOf(width, height).coerceAtLeast(240)
        val scale = minOf(1.0, 1600.0 / longEdge, 900.0 / shortEdge)
        val outW = ((width * scale).toInt().coerceAtLeast(320)) and -2
        val outH = ((height * scale).toInt().coerceAtLeast(240)) and -2
        return outW to outH
    }

    private fun currentDisplayMetrics(): DisplayMetrics = DisplayMetrics().also { metrics ->
        @Suppress("DEPRECATION")
        (getSystemService(WINDOW_SERVICE) as WindowManager).defaultDisplay.getRealMetrics(metrics)
    }

    private fun newImageReader(width: Int, height: Int, handler: Handler): ImageReader =
        ImageReader.newInstance(width, height, android.graphics.PixelFormat.RGBA_8888, 2).also { imageReader ->
            imageReader.setOnImageAvailableListener({ source ->
                // Drain frames off the main thread to validate surface delivery; encoding is a later change.
                source.acquireLatestImage()?.close()
            }, handler)
        }

    private fun resizeCaptureForRotation() {
        val handler = captureHandler ?: return
        val display = virtualDisplay ?: return
        runCatching {
            val metrics = currentDisplayMetrics()
            val (width, height) = fitCaptureSize(metrics.widthPixels, metrics.heightPixels)
            if (width == captureWidth && height == captureHeight && metrics.densityDpi == captureDpi) return
            val nextReader = newImageReader(width, height, handler)
            val previousReader = reader
            try {
                display.resize(width, height, metrics.densityDpi)
                display.setSurface(nextReader.surface)
                reader = nextReader
                captureWidth = width
                captureHeight = height
                captureDpi = metrics.densityDpi
                previousReader?.close()
            } catch (error: Throwable) {
                nextReader.close()
                throw error
            }
        }.onFailure {
            updateState(MobileHostState.Stopped)
            stopSelf()
        }
    }

    companion object {
        private const val CHANNEL_ID = "screenbridge_mobile_host"
        private const val NOTIFICATION_ID = 1002
        private const val EXTRA_RESULT_CODE = "result_code"
        private const val EXTRA_RESULT_DATA = "result_data"
        private val _state = MutableStateFlow(MobileHostState.Stopped)
        val state: StateFlow<MobileHostState> = _state.asStateFlow()

        fun start(context: Context, resultCode: Int, data: Intent) {
            val intent = Intent(context, MobileHostService::class.java)
                .putExtra(EXTRA_RESULT_CODE, resultCode)
                .putExtra(EXTRA_RESULT_DATA, data)
            ContextCompat.startForegroundService(context, intent)
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, MobileHostService::class.java))
        }
    }
}
