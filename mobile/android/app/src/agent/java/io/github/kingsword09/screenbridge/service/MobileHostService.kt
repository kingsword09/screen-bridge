package io.github.kingsword09.screenbridge.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.hardware.display.DisplayManager
import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.os.IBinder
import android.os.Process
import android.os.Bundle
import android.os.BatteryManager
import android.os.Debug
import android.os.SystemClock
import android.util.DisplayMetrics
import android.view.WindowManager
import android.view.Surface
import android.content.pm.ServiceInfo
import androidx.core.content.ContextCompat
import io.github.kingsword09.screenbridge.R
import io.github.kingsword09.screenbridge.core.ScreenBridgeNative
import io.github.kingsword09.screenbridge.media.H264AnnexB
import io.github.kingsword09.screenbridge.model.MobileHostLifecycle
import io.github.kingsword09.screenbridge.model.MobileHostMetrics
import io.github.kingsword09.screenbridge.model.MobileHostMetricsRecorder
import io.github.kingsword09.screenbridge.model.MobileHostState
import io.github.kingsword09.screenbridge.model.SurfacePresentationClock
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Explicitly authorized Android view-only host. MediaProjection feeds a bounded low-latency
 * MediaCodec surface encoder; the existing v3 PAKE/UDP transport sends its H.264 access units.
 * Input/audio/file flags remain withheld until those capabilities are independently implemented.
 */
class MobileHostService : Service() {
    private var projection: MediaProjection? = null
    private var virtualDisplay: android.hardware.display.VirtualDisplay? = null
    private var captureThread: HandlerThread? = null
    private var captureHandler: Handler? = null
    private var encoder: MediaCodec? = null
    private var encoderSurface: Surface? = null
    private var encoderThread: Thread? = null
    private val encoderRunning = AtomicBoolean(false)
    private val firstFrameProduced = AtomicBoolean(false)
    private val shuttingDown = AtomicBoolean(false)
    private var sessionStarted = false
    private var nativeHostHandle = 0L
    private var hostPassword = ""
    private var hostPort = 47800
    private var parameterSets: ByteArray? = null
    private var displayManager: DisplayManager? = null
    private var displayListener: DisplayManager.DisplayListener? = null
    private var captureWidth = 0
    private var captureHeight = 0
    private var captureDpi = 0
    private var metricsRecorder: MobileHostMetricsRecorder? = null
    private var lastMetricsSampleAtMs = 0L
    private var surfacePresentationClock: SurfacePresentationClock? = null
    private var loggedSurfaceTiming = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            shuttingDown.set(true)
            stopSelf()
            return START_NOT_STICKY
        }
        if (sessionStarted) {
            _error.value = "Android Agent 已在运行；请先停止当前屏幕共享再重新授权。"
            return START_NOT_STICKY
        }
        sessionStarted = true
        shuttingDown.set(false)
        val resultCode = intent?.getIntExtra(EXTRA_RESULT_CODE, Int.MIN_VALUE) ?: Int.MIN_VALUE
        @Suppress("DEPRECATION")
        val resultData = intent?.getParcelableExtra<Intent>(EXTRA_RESULT_DATA)
        hostPassword = intent?.getStringExtra(EXTRA_PASSWORD).orEmpty()
        hostPort = intent?.getIntExtra(EXTRA_PORT, DEFAULT_HOST_PORT) ?: DEFAULT_HOST_PORT
        _error.value = null
        if (resultCode == Int.MIN_VALUE || resultData == null || hostPassword.length < 8) {
            _error.value = "屏幕共享启动参数无效，检查被控密码后重试。"
            updateState(MobileHostState.Stopped)
            stopSelf()
            return START_NOT_STICKY
        }
        updateState(MobileHostState.Starting)
        try {
            val startedAtMs = SystemClock.elapsedRealtime()
            metricsRecorder = MobileHostMetricsRecorder(startedAtMs, batteryPercent())
            lastMetricsSampleAtMs = 0L
            _metrics.value = MobileHostMetrics()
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
                    val decision = MobileHostLifecycle.projectionStopped(shuttingDown.get())
                    shuttingDown.set(true)
                    _error.value = decision.error
                    updateState(decision.state)
                    stopSelf()
                }
            }, handler)
            updateState(MobileHostState.Authorized)
            val metrics = currentDisplayMetrics()
            val (width, height) = fitCaptureSize(metrics.widthPixels, metrics.heightPixels)
            captureWidth = width
            captureHeight = height
            captureDpi = metrics.densityDpi
            val surface = createEncoderSurface(width, height, fps = TARGET_FPS)
            nativeHostHandle = ScreenBridgeNative.hostStart(
                hostPassword,
                hostPort,
                width,
                height,
                TARGET_FPS,
                TARGET_BITRATE_KBPS,
            )
            check(nativeHostHandle != 0L) { "无法启动 Android Agent v3 监听服务" }
            activeNativeHostHandle = nativeHostHandle
            // Initialize native net::now_us before any captured frame. Its origin is independent
            // of Android uptime and must be measured, never guessed from the first output PTS.
            ScreenBridgeNative.hostNowUs()
            surfacePresentationClock = SurfacePresentationClock(System.nanoTime() / 1_000L)
            loggedSurfaceTiming = false
            firstFrameProduced.set(false)
            virtualDisplay = capture.createVirtualDisplay(
                "ScreenBridge mobile host probe",
                width,
                height,
                captureDpi,
                DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR,
                surface,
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
            startEncoderDrain()
            handler.postDelayed({
                if (!firstFrameProduced.get() && !shuttingDown.get()) {
                    val decision = MobileHostLifecycle.firstFrameTimedOut(_state.value)
                    if (decision.error != null) {
                        shuttingDown.set(true)
                        _error.value = decision.error
                        updateState(decision.state)
                        stopSelf()
                    }
                }
            }, FIRST_FRAME_TIMEOUT_MS)
        } catch (error: Throwable) {
            shuttingDown.set(true)
            _error.value = error.message ?: "屏幕共享服务无法启动"
            updateState(MobileHostState.Stopped)
            stopSelf()
        }
        return START_NOT_STICKY
    }

    override fun onDestroy() {
        shuttingDown.set(true)
        displayListener?.let { listener -> displayManager?.unregisterDisplayListener(listener) }
        virtualDisplay?.release()
        if (nativeHostHandle != 0L) ScreenBridgeNative.hostStop(nativeHostHandle)
        activeNativeHostHandle = 0L
        nativeHostHandle = 0L
        stopEncoder()
        projection?.stop()
        stopForeground(STOP_FOREGROUND_REMOVE)
        captureThread?.quitSafely()
        virtualDisplay = null
        projection = null
        hostPassword = ""
        captureHandler = null
        captureThread = null
        displayListener = null
        displayManager = null
        sessionStarted = false
        captureWidth = 0
        captureHeight = 0
        captureDpi = 0
        metricsRecorder?.let { _metrics.value = it.snapshot(SystemClock.elapsedRealtime()) }
        metricsRecorder = null
        updateState(MobileHostState.Stopped)
        super.onDestroy()
    }

    private fun notification(): Notification {
        val manager = getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel(CHANNEL_ID, "ScreenBridge 被控端", NotificationManager.IMPORTANCE_LOW))
        val stopIntent = PendingIntent.getService(
            this,
            1,
            Intent(this, MobileHostService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        return Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_session)
            .setContentTitle("ScreenBridge 屏幕共享")
            .setContentText("等待局域网控制端；当前仅支持画面共享")
            .setOngoing(true)
            .addAction(Notification.Action.Builder(null, "停止共享", stopIntent).build())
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

    private fun createEncoderSurface(width: Int, height: Int, fps: Int): Surface {
        val format = MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, width, height).apply {
            setInteger(MediaFormat.KEY_COLOR_FORMAT, MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface)
            setInteger(MediaFormat.KEY_BIT_RATE, TARGET_BITRATE_KBPS * 1000)
            setInteger(MediaFormat.KEY_FRAME_RATE, fps)
            // API 29+: bound Surface input before encoding; KEY_FRAME_RATE alone is a hint.
            setFloat(MediaFormat.KEY_MAX_FPS_TO_ENCODER, fps.toFloat())
            setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 1)
            if (Build.VERSION.SDK_INT >= 30) setInteger(MediaFormat.KEY_LOW_LATENCY, 1)
        }
        val codec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
        codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
        val surface = codec.createInputSurface()
        codec.start()
        encoder = codec
        encoderSurface = surface
        return surface
    }

    private fun startEncoderDrain() {
        val codec = encoder ?: error("Android H.264 encoder was not created")
        encoderRunning.set(true)
        encoderThread = Thread({ drainEncoder(codec) }, "screenbridge-android-h264-drain").apply {
            priority = Thread.MAX_PRIORITY - 1
            start()
        }
    }

    private fun drainEncoder(codec: MediaCodec) {
        val info = MediaCodec.BufferInfo()
        while (encoderRunning.get()) {
            try {
                if (nativeHostHandle != 0L && ScreenBridgeNative.hostTakeKeyframeRequest(nativeHostHandle)) {
                    codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) })
                }
                when (val index = codec.dequeueOutputBuffer(info, 10_000)) {
                    MediaCodec.INFO_OUTPUT_FORMAT_CHANGED -> parameterSets = readParameterSets(codec.outputFormat)
                    MediaCodec.INFO_TRY_AGAIN_LATER -> Unit
                    else -> if (index >= 0) {
                        try {
                            val output = codec.getOutputBuffer(index)
                            if (info.size > 0 && output != null) {
                                output.position(info.offset)
                                output.limit(info.offset + info.size)
                                val raw = ByteArray(info.size)
                                output.get(raw)
                                if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) {
                                    parameterSets = H264AnnexB.convert(raw) ?: parameterSets
                                } else {
                                    val annexB = H264AnnexB.convert(raw)
                                    if (annexB != null) {
                                        val keyframe = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
                                        val frame = if (keyframe) H264AnnexB.withParameterSets(annexB, parameterSets) else annexB
                                        val host = nativeHostHandle
                                        val timing = surfacePresentationTimestamp(info.presentationTimeUs)
                                        val accepted = host != 0L && ScreenBridgeNative.hostPushFrame(
                                            host,
                                            frame,
                                            keyframe,
                                            timing.hostPresentationUs,
                                        )
                                        metricsRecorder?.recordEncodedFrame(
                                            frame.size,
                                            accepted,
                                            SystemClock.elapsedRealtime(),
                                        )
                                        // The native host retains recent frames before a viewer's
                                        // authenticated U_HELLO; `accepted == false` alone does
                                        // not mean capture or encoding failed. Streaming reflects
                                        // a produced frame. The separate metric reports delivery.
                                        if (host != 0L && frame.isNotEmpty() &&
                                            frame.size <= MAX_HOST_FRAME_BYTES && !shuttingDown.get() &&
                                            firstFrameProduced.compareAndSet(false, true)
                                        ) {
                                            updateState(MobileHostLifecycle.frameProduced(_state.value))
                                        }
                                    }
                                }
                            }
                        } finally {
                            codec.releaseOutputBuffer(index, false)
                        }
                    }
                }
                publishMetricsIfDue()
            } catch (error: IllegalStateException) {
                if (encoderRunning.get()) {
                    android.util.Log.w(TAG, "Android encoder stopped: ${error.message}")
                    shuttingDown.set(true)
                    _error.value = error.message ?: "Android H.264 编码器异常停止"
                    updateState(MobileHostState.Stopped)
                    stopSelf()
                }
                break
            }
        }
    }

    private fun surfacePresentationTimestamp(presentationUs: Long): SurfacePresentationClock.Timestamp {
        val clock = surfacePresentationClock ?: error("屏幕帧时钟尚未初始化，已停止共享。")
        // A scheduled pause across JNI may widen a clock sample. Retry the bounded measurement
        // without changing PTS or assuming that encoding completed at capture time.
        repeat(3) {
            val beforeUs = System.nanoTime() / 1_000L
            val nativeUs = ScreenBridgeNative.hostNowUs()
            val afterUs = System.nanoTime() / 1_000L
            val timing = clock.convert(
                presentationUs,
                SurfacePresentationClock.ClockSample(beforeUs, nativeUs, afterUs),
            )
            if (timing != null) {
                if (!loggedSurfaceTiming) {
                    android.util.Log.i(
                        TAG,
                        "Surface presentation timing validated: presentation_to_encoder_output_us=" +
                            timing.presentationToSampleUs + " bridge_uncertainty_us=" +
                            timing.calibrationUncertaintyUs + "; physical-display end-to-end latency is unmeasured",
                    )
                    loggedSurfaceTiming = true
                }
                return timing
            }
        }
        // The v3 video header has no explicit unavailable-timing flag. Stop instead of sending
        // a fabricated output-time capture timestamp that would produce falsely low latency.
        error("设备返回的屏幕帧时间戳无效，无法可靠测量延迟，已停止共享。")
    }

    private fun publishMetricsIfDue() {
        val now = SystemClock.elapsedRealtime()
        if (now - lastMetricsSampleAtMs < METRICS_SAMPLE_INTERVAL_MS) return
        lastMetricsSampleAtMs = now
        val recorder = metricsRecorder ?: return
        recorder.recordSystemSample(
            atMs = now,
            processCpuTimeMs = Process.getElapsedCpuTime(),
            pssKb = Debug.getPss(),
            batteryPercent = batteryPercent(),
            processorCount = Runtime.getRuntime().availableProcessors(),
        )
        _metrics.value = recorder.snapshot(now)
    }

    private fun batteryPercent(): Int? = runCatching {
        getSystemService(BatteryManager::class.java)
            ?.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)
            ?.takeIf { it in 0..100 }
    }.getOrNull()

    private fun readParameterSets(format: MediaFormat): ByteArray? {
        val chunks = listOf("csd-0", "csd-1").mapNotNull { key ->
            if (!format.containsKey(key)) null else format.getByteBuffer(key)?.let { buffer ->
                val copy = buffer.duplicate()
                ByteArray(copy.remaining()).also(copy::get)
            }
        }
        if (chunks.isEmpty()) return null
        val combined = ByteArray(chunks.sumOf { it.size })
        var offset = 0
        chunks.forEach { chunk -> chunk.copyInto(combined, offset); offset += chunk.size }
        return H264AnnexB.convert(combined) ?: combined
    }

    private fun requestSyncFrame() {
        encoder?.let { codec ->
            runCatching { codec.setParameters(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) }) }
        }
    }

    private fun stopEncoder() {
        encoderRunning.set(false)
        encoderThread?.interrupt()
        runCatching { encoderThread?.join(1000) }
        encoderThread = null
        encoderSurface?.release()
        encoderSurface = null
        encoder?.let { codec ->
            runCatching { codec.stop() }
            codec.release()
        }
        encoder = null
        parameterSets = null
        surfacePresentationClock = null
    }

    private fun resizeCaptureForRotation() {
        val display = virtualDisplay ?: return
        runCatching {
            val metrics = currentDisplayMetrics()
            // The negotiated v3 stream shape stays fixed during this probe; the virtual display
            // scales the rotated screen into it and requests a fresh IDR for clean decoder recovery.
            captureDpi = metrics.densityDpi
            display.resize(captureWidth, captureHeight, captureDpi)
            requestSyncFrame()
        }.onFailure {
            shuttingDown.set(true)
            updateState(MobileHostState.Stopped)
            stopSelf()
        }
    }

    companion object {
        private const val TAG = "ScreenBridgeMobileHost"
        private const val DEFAULT_HOST_PORT = 47800
        private const val TARGET_FPS = 30
        private const val TARGET_BITRATE_KBPS = 4_000
        private const val MAX_HOST_FRAME_BYTES = 8 * 1024 * 1024
        private const val FIRST_FRAME_TIMEOUT_MS = 15_000L
        private const val METRICS_SAMPLE_INTERVAL_MS = 1_000L
        private const val CHANNEL_ID = "screenbridge_mobile_host"
        private const val NOTIFICATION_ID = 1002
        private const val EXTRA_RESULT_CODE = "result_code"
        private const val EXTRA_RESULT_DATA = "result_data"
        private const val EXTRA_PASSWORD = "host_password"
        private const val EXTRA_PORT = "host_port"
        private const val ACTION_STOP = "io.github.kingsword09.screenbridge.STOP_MOBILE_HOST"
        private val _state = MutableStateFlow(MobileHostState.Stopped)
        val state: StateFlow<MobileHostState> = _state.asStateFlow()
        private val _error = MutableStateFlow<String?>(null)
        val error: StateFlow<String?> = _error.asStateFlow()
        private val _metrics = MutableStateFlow(MobileHostMetrics())
        val metrics: StateFlow<MobileHostMetrics> = _metrics.asStateFlow()

        fun start(context: Context, resultCode: Int, data: Intent, password: String, port: Int = DEFAULT_HOST_PORT) {
            val intent = Intent(context, MobileHostService::class.java)
                .putExtra(EXTRA_RESULT_CODE, resultCode)
                .putExtra(EXTRA_RESULT_DATA, data)
                .putExtra(EXTRA_PASSWORD, password)
                .putExtra(EXTRA_PORT, port)
            ContextCompat.startForegroundService(context, intent)
        }

        fun reportPermissionDenied() {
            val decision = MobileHostLifecycle.permissionDenied()
            _error.value = decision.error
            _state.value = decision.state
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, MobileHostService::class.java))
        }

        @Volatile private var activeNativeHostHandle = 0L

        fun hasViewer(): Boolean = activeNativeHostHandle != 0L &&
            ScreenBridgeNative.hostHasViewer(activeNativeHostHandle)

        fun localIpv4Addresses(): List<String> = runCatching {
            java.net.NetworkInterface.getNetworkInterfaces().toList()
                .filter { it.isUp && !it.isLoopback }
                .flatMap { it.inetAddresses.toList() }
                .filterIsInstance<java.net.Inet4Address>()
                .filterNot { it.isLoopbackAddress || it.isLinkLocalAddress }
                .map { it.hostAddress }
                .distinct()
                .sorted()
        }.getOrDefault(emptyList())
    }
}
