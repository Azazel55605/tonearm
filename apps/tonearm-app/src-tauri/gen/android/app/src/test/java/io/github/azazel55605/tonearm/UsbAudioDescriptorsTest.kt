package io.github.azazel55605.tonearm

import org.junit.Assert.*
import org.junit.Test

class UsbAudioDescriptorsTest {
    private fun bytes(vararg groups: String) =
        groups
            .joinToString(" ")
            .trim()
            .split(Regex("\\s+"))
            .map { it.toInt(16).toByte() }
            .toByteArray()

    // Stereo UAC2 USB-streaming terminal, two selectable clocks and 32-bit asynchronous OUT with
    // feedback.
    private val uac2 =
        bytes(
            "09 02 00 00 02 01 00 80 32",
            "08 0b 02 02 01 00 20 00",
            "09 04 02 00 00 01 01 20 00",
            "08 24 0a 10 03 07 00 00",
            "08 24 0a 11 03 01 00 00",
            "09 24 0b 12 02 10 11 03 00",
            "11 24 02 01 01 01 00 12 02 03 00 00 00 00 00 00 00",
            "09 04 03 00 00 01 02 20 00",
            "09 04 03 01 02 01 02 20 00",
            "10 24 01 01 00 01 01 00 00 00 02 03 00 00 00 00",
            "06 24 02 01 04 20",
            "07 05 01 05 88 01 01",
            "08 25 01 00 00 00 00 00",
            "07 05 82 11 04 00 04",
        )

    @Test
    fun resolvesTheSelectedClockAndKeepsSubslotAndFeedbackTogether() {
        val l = UsbAudioLayout.parse(uac2, 1)
        val mode = l.modes.single()
        assertEquals(2, mode.control)
        assertEquals(32, mode.bits)
        assertEquals(4, mode.bytes)
        assertEquals(392, mode.out.packetBytes)
        assertEquals(0x82, mode.feedback?.address)
        assertEquals(UsbClock(0x10, true), l.clock(mode) { 1 })
        assertEquals(UsbClock(0x11, false), l.clock(mode) { 2 })
        assertNull(l.clock(mode) { 3 })
        assertNull(l.clock(mode) { null })
        assertTrue(UsbAudioLayout.parse(uac2, 2).modes.isEmpty())
        assertTrue(UsbAudioLayout.parse(uac2.copyOf(uac2.size - 7), 1).modes.isEmpty())
    }

    @Test
    fun uac1RatesDoNotLeakAcrossConfigurationsOrInterfaces() {
        val raw =
            bytes(
                "09 02 00 00 02 01 00 80 32",
                "09 04 00 00 00 01 01 00 00",
                "09 04 01 01 01 01 02 00 00",
                "07 24 01 01 01 01 00",
                "0e 24 02 01 02 03 18 02 44 ac 00 00 77 01",
                "09 05 01 09 40 02 01 00 00",
                "07 25 01 01 00 00 00",
            )
        val m = UsbAudioLayout.parse(raw, 1).modes.single()
        assertTrue(m.rateControl)
        assertEquals(24, m.bits)
        assertEquals(listOf(44100, 96000), m.rates.map { it.min })
        assertEquals(listOf(96000, 44100), rankedUsbRates(384000, 192000, m.rates))
        val r = listOf(UsbRateRange(48000, 384000, 48000))
        assertEquals(384000, rankedUsbRates(384000, 0, r).first())
        assertEquals(192000, rankedUsbRates(384000, 192000, r).first())
        for (n in uac2.indices) UsbAudioLayout.parse(uac2.copyOf(n), 1)
    }
}
