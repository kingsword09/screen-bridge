package io.github.kingsword09.screenbridge.media

/** Converts MediaCodec length-prefixed access units into the Annex-B framing used by v3. */
object H264AnnexB {
    private val startCode = byteArrayOf(0, 0, 0, 1)

    fun convert(data: ByteArray): ByteArray? {
        if (data.isEmpty()) return null
        if (findStartCode(data, 0) >= 0) return data
        val out = java.io.ByteArrayOutputStream(data.size + 16)
        var offset = 0
        while (offset < data.size) {
            if (data.size - offset < 4) return null
            val size = ((data[offset].toInt() and 0xff) shl 24) or
                ((data[offset + 1].toInt() and 0xff) shl 16) or
                ((data[offset + 2].toInt() and 0xff) shl 8) or
                (data[offset + 3].toInt() and 0xff)
            offset += 4
            if (size <= 0 || size > data.size - offset) return null
            out.write(startCode)
            out.write(data, offset, size)
            offset += size
        }
        return out.toByteArray()
    }

    fun withParameterSets(accessUnit: ByteArray, parameterSets: ByteArray?): ByteArray {
        if (parameterSets == null || parameterSets.isEmpty() || containsSpsAndPps(accessUnit)) return accessUnit
        return ByteArray(parameterSets.size + accessUnit.size).also {
            parameterSets.copyInto(it)
            accessUnit.copyInto(it, parameterSets.size)
        }
    }

    fun containsSpsAndPps(data: ByteArray): Boolean {
        var sps = false
        var pps = false
        var offset = 0
        while (offset < data.size) {
            val start = findStartCode(data, offset)
            if (start < 0) break
            val prefix = if (start + 3 < data.size && data[start + 2] == 0.toByte() && data[start + 3] == 1.toByte()) 4 else 3
            val nal = start + prefix
            if (nal < data.size) {
                when (data[nal].toInt() and 0x1f) {
                    7 -> sps = true
                    8 -> pps = true
                }
            }
            offset = nal + 1
        }
        return sps && pps
    }

    private fun findStartCode(data: ByteArray, from: Int): Int {
        var i = from
        while (i + 3 <= data.size) {
            if (data[i] == 0.toByte() && data[i + 1] == 0.toByte() &&
                (data[i + 2] == 1.toByte() || (i + 3 < data.size && data[i + 2] == 0.toByte() && data[i + 3] == 1.toByte()))
            ) return i
            i++
        }
        return -1
    }
}
