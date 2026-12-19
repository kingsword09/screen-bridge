package io.github.kingsword09.screenbridge.model

/**
 * Bridges the Android VirtualDisplay surface presentation clock to the native host clock.
 *
 * This is not the time a physical display was scanned out or a user action occurred. AOSP's
 * VirtualDisplaySurface queues its output with systemTime() (CLOCK_MONOTONIC); an ordinary
 * GraphicBufferSource encoder preserves that timestamp in microseconds. Neither time-lapse,
 * input timestamp offsets nor repeated-frame timestamps may be enabled on this encoder.
 * BufferInfo itself only promises an input-derived PTS, so vendor timestamps outside the
 * current monotonic session are rejected rather than rebased from the first encoded frame.
 *
 * Sources:
 * https://android.googlesource.com/platform/frameworks/native/+/android10-release/services/surfaceflinger/DisplayHardware/VirtualDisplaySurface.cpp
 * https://android.googlesource.com/platform/frameworks/av/+/android10-release/media/libstagefright/bqhelper/GraphicBufferSource.cpp
 * https://android.googlesource.com/platform/system/core/+/android10-release/libutils/include/utils/Timers.h
 * https://android.googlesource.com/platform/libcore/+/android10-release/ojluni/src/main/native/System.c
 * https://developer.android.com/reference/android/media/MediaCodec.BufferInfo#presentationTimeUs
 *
 * Every native-clock read is bracketed by System.nanoTime() reads. Mapping uses the later
 * bracket endpoint, making the mapped timestamp conservatively early by at most the bracket
 * width plus microsecond rounding. Scheduling/JNI overhead cannot shorten the measured interval.
 * No clock origin is inferred from an encoder output time or the first PTS.
 */
internal class SurfacePresentationClock(
    private val sessionStartMonotonicUs: Long,
    private val maxFrameAgeUs: Long = 5_000_000L,
    private val maxSampleSpanUs: Long = 1_000L,
) {
    data class ClockSample(
        val monotonicBeforeUs: Long,
        val nativeUs: Long,
        val monotonicAfterUs: Long,
    )

    data class Timestamp(
        val hostPresentationUs: Long,
        val calibrationUncertaintyUs: Long,
        val presentationToSampleUs: Long,
    )

    private var previousPresentationUs: Long? = null
    private var previousHostPresentationUs: Long? = null
    private var previousSample: ClockSample? = null

    init {
        require(sessionStartMonotonicUs > 0L)
        require(maxFrameAgeUs > 0L && maxSampleSpanUs > 0L)
    }

    /** Null means timing is unavailable: never substitute an encoder-output timestamp. */
    fun convert(presentationTimeUs: Long, sample: ClockSample): Timestamp? {
        if (presentationTimeUs <= 0L || presentationTimeUs < sessionStartMonotonicUs) return null
        if (sample.monotonicBeforeUs < sessionStartMonotonicUs || sample.nativeUs < 0L) return null
        if (sample.monotonicAfterUs < sample.monotonicBeforeUs) return null
        val spanUs = sample.monotonicAfterUs - sample.monotonicBeforeUs
        if (spanUs > maxSampleSpanUs) return null
        // A VirtualDisplay frame must already have been presented before it can be encoded.
        if (presentationTimeUs > sample.monotonicBeforeUs) return null
        // nanoTime and the native clock are truncated to microseconds. One extra microsecond
        // keeps the lower bound conservative even if the reads straddle a rounding boundary.
        val ageUs = sample.monotonicAfterUs - presentationTimeUs + 1L
        if (ageUs > maxFrameAgeUs) return null
        if (previousPresentationUs?.let { presentationTimeUs <= it } == true) return null
        previousSample?.let { previous ->
            if (sample.monotonicBeforeUs < previous.monotonicAfterUs || sample.nativeUs < previous.nativeUs) {
                return null
            }
        }
        // Separate origins are measured by the bracket, not assumed equal or inferred from PTS.
        val hostPresentationUs = sample.nativeUs - ageUs
        if (hostPresentationUs <= 0L) return null
        if (previousHostPresentationUs?.let { hostPresentationUs <= it } == true) return null
        previousPresentationUs = presentationTimeUs
        previousHostPresentationUs = hostPresentationUs
        previousSample = sample
        return Timestamp(hostPresentationUs, spanUs + 2L, ageUs)
    }
}
