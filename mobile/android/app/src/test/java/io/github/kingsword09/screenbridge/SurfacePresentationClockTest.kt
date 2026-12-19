package io.github.kingsword09.screenbridge

import io.github.kingsword09.screenbridge.model.SurfacePresentationClock
import io.github.kingsword09.screenbridge.model.SurfacePresentationClock.ClockSample
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class SurfacePresentationClockTest {
    @Test
    fun convertsAndroidUptimeToTheIndependentNativeClockOrigin() {
        val androidOriginUs = 800_000_000_000L
        val clock = SurfacePresentationClock(sessionStartMonotonicUs = androidOriginUs)
        val timestamp = clock.convert(
            androidOriginUs + 20_000,
            ClockSample(androidOriginUs + 50_000, 1_050_000, androidOriginUs + 50_020),
        )!!

        assertEquals(1_019_979L, timestamp.hostPresentationUs)
        assertEquals(30_021L, timestamp.presentationToSampleUs)
        assertEquals(22L, timestamp.calibrationUncertaintyUs)
    }

    @Test
    fun handlesANativeClockWhoseNumericOriginIsLargerThanTheAndroidClock() {
        val clock = SurfacePresentationClock(sessionStartMonotonicUs = 1_000)
        val timestamp = clock.convert(2_000, ClockSample(10_000, 800_000_000_000, 10_010))!!
        assertEquals(799_999_991_989L, timestamp.hostPresentationUs)
    }

    @Test
    fun bracketOverheadMakesTheTimestampEarlierAndNeverHidesEncodingTime() {
        val clock = SurfacePresentationClock(sessionStartMonotonicUs = 100_000)
        val timestamp = clock.convert(120_000, ClockSample(150_000, 1_000_000, 150_500))!!

        // Use the earlier endpoint with an extra microsecond for clock rounding.
        assertEquals(969_499L, timestamp.hostPresentationUs)
        assertEquals(30_501L, 1_000_000L - timestamp.hostPresentationUs)
        assertEquals(502L, timestamp.calibrationUncertaintyUs)
    }

    @Test
    fun rejectsZeroNegativeFutureAndPreviousSessionPresentationTimes() {
        val clock = SurfacePresentationClock(sessionStartMonotonicUs = 1_000)
        val sample = ClockSample(5_000, 10_000, 5_010)
        for (pts in listOf(0L, -1L, 999L, 5_001L, Long.MAX_VALUE)) {
            assertNull(clock.convert(pts, sample))
        }
        assertNotNull(clock.convert(2_000, sample))
    }

    @Test
    fun rejectsStaleFramesWithoutMovingTheClockOriginToTheOutputTime() {
        val clock = SurfacePresentationClock(sessionStartMonotonicUs = 1_000, maxFrameAgeUs = 50_000)
        assertNull(clock.convert(1_000, ClockSample(100_000, 1_000_000, 100_010)))
        assertNotNull(clock.convert(90_000, ClockSample(100_000, 1_000_000, 100_010)))
    }

    @Test
    fun rejectsAnUnboundedOrBackwardsCalibrationSampleAndAllowsARetry() {
        val clock = SurfacePresentationClock(sessionStartMonotonicUs = 1_000)
        assertNull(clock.convert(2_000, ClockSample(5_000, 10_000, 6_001)))
        assertNull(clock.convert(2_000, ClockSample(5_000, 10_000, 4_999)))
        assertNull(clock.convert(2_000, ClockSample(999, 10_000, 1_010)))
        assertNull(clock.convert(2_000, ClockSample(5_000, -1, 5_010)))
        assertNotNull(clock.convert(2_000, ClockSample(5_000, 10_000, 5_010)))
    }

    @Test
    fun rejectsDuplicateAndReorderedPresentationTimes() {
        val clock = SurfacePresentationClock(sessionStartMonotonicUs = 1_000)
        assertNotNull(clock.convert(2_000, ClockSample(5_000, 10_000, 5_010)))
        assertNull(clock.convert(2_000, ClockSample(6_000, 11_000, 6_010)))
        assertNull(clock.convert(1_999, ClockSample(6_000, 11_000, 6_010)))
        assertNotNull(clock.convert(3_000, ClockSample(6_000, 11_000, 6_010)))
    }

    @Test
    fun rejectsTimeBeforeTheNativeClockWasInitializedAndHostTimestampRegression() {
        val clock = SurfacePresentationClock(sessionStartMonotonicUs = 1_000)
        assertNull(clock.convert(2_000, ClockSample(5_000, 3_000, 5_010)))
        assertNotNull(clock.convert(2_000, ClockSample(5_000, 10_000, 5_010)))
        assertNull(clock.convert(3_000, ClockSample(8_000, 10_500, 8_010)))
    }

    @Test
    fun rejectsClockRegressionRatherThanRecalibratingToIt() {
        val clock = SurfacePresentationClock(sessionStartMonotonicUs = 1_000)
        assertNotNull(clock.convert(2_000, ClockSample(5_000, 10_000, 5_010)))
        assertNull(clock.convert(3_000, ClockSample(5_005, 11_000, 5_015)))
        assertNull(clock.convert(3_000, ClockSample(6_000, 9_999, 6_010)))
    }
}
