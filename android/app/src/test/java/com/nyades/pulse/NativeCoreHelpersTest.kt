package com.nyades.pulse

import com.nyades.pulse.data.defaultTouchZones
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class NativeCoreHelpersTest {
    @Test
    fun hexAndRrEncodingRoundTrip() {
        val sample = byteArrayOf(0x5A, 0x00, 0xFF.toByte(), 0x1A)
        val hex = ByteCodec.bytesToHex(sample)
        assertEquals("5A00FF1A", hex)
        assertArrayEquals(sample, ByteCodec.hexToBytes(hex))

        val rr = ByteCodec.rrListToBeBytes(listOf(800, 1024))
        assertArrayEquals(byteArrayOf(0x03, 0x20, 0x04, 0x00), rr)
    }

    @Test
    fun touchZonesHaveEightDistinctBodyZones() {
        val zones = defaultTouchZones()
        assertEquals(8, zones.size)
        assertEquals(8, zones.map { it.address }.toSet().size)
    }
}
