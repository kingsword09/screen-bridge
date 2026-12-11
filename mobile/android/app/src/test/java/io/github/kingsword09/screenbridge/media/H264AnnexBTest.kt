package io.github.kingsword09.screenbridge.media

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class H264AnnexBTest {
    @Test
    fun convertsLengthPrefixedAccessUnitsToAnnexB() {
        val lengthPrefixed = byteArrayOf(0, 0, 0, 2, 0x67, 0x64, 0, 0, 0, 2, 0x68, 0xEE.toByte())

        val converted = H264AnnexB.convert(lengthPrefixed)

        assertArrayEquals(
            byteArrayOf(0, 0, 0, 1, 0x67, 0x64, 0, 0, 0, 1, 0x68, 0xEE.toByte()),
            converted,
        )
    }

    @Test
    fun keepsAnnexBAndRejectsMalformedLengths() {
        val annexB = byteArrayOf(0, 0, 0, 1, 0x65, 0x01)

        assertArrayEquals(annexB, H264AnnexB.convert(annexB))
        assertNull(H264AnnexB.convert(byteArrayOf(0, 0, 0, 4, 0x67)))
        assertNull(H264AnnexB.convert(byteArrayOf(0, 0, 0)))
    }

    @Test
    fun prependsCodecParameterSetsWhenAnIdrOmitsThem() {
        val parameterSets = byteArrayOf(0, 0, 0, 1, 0x67, 0x64, 0, 0, 0, 1, 0x68, 0xEE.toByte())
        val idr = byteArrayOf(0, 0, 0, 1, 0x65, 0x88.toByte())

        assertTrue(H264AnnexB.containsSpsAndPps(parameterSets))
        assertFalse(H264AnnexB.containsSpsAndPps(idr))
        assertArrayEquals(parameterSets + idr, H264AnnexB.withParameterSets(idr, parameterSets))
        assertArrayEquals(parameterSets, H264AnnexB.withParameterSets(parameterSets, parameterSets))
    }
}
