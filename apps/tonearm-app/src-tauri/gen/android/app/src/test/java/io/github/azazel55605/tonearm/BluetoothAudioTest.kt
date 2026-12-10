package io.github.azazel55605.tonearm

import android.media.AudioFormat
import org.junit.Assert.*
import org.junit.Test

class BluetoothAudioTest {
    private val sbc = WirelessFormat(0, "SBC", 48000, 16)
    private val caps =
        listOf(
            CodecOffer(0, "SBC", listOf(44100, 48000), listOf(16)),
            CodecOffer(88, "LHDC V5", listOf(44100, 48000, 96000, 192000), listOf(16, 24, 32)),
        )

    @Test
    fun choosesOnlySelectableRatesAndDistinguishesLhdcFromOtherCodecs() {
        assertEquals(
            WirelessFormat(88, "LHDC V5", 192000, 32),
            chooseWireless("highest", 44100, 16, 0, sbc, caps),
        )
        assertEquals(
            WirelessFormat(88, "LHDC V5", 96000, 24),
            chooseWireless("match", 96000, 24, 0, sbc, caps),
        )
        assertEquals(96000, chooseWireless("highest", 384000, 24, 96000, sbc, caps)?.rate)
        assertEquals(sbc, chooseWireless("highest", 384000, 24, 0, sbc, caps.take(1)))
        assertEquals(96000, chooseWireless("highest", 384000, 32, 0, sbc, caps, 192000)?.rate)
        assertNull(chooseWireless("highest", 48000, 16, 0, sbc, emptyList()))
    }

    @Test
    fun reversionRetriesAreBoundedAndResetOnConfirmation() {
        val r = CodecRetries()
        assertTrue(r.shouldRequest(0))
        assertFalse(r.shouldRequest(10))
        assertTrue(r.shouldRequest(2000))
        assertTrue(r.shouldRequest(6000))
        assertFalse(r.shouldRequest(60000))
        r.confirmed()
        assertTrue(r.shouldRequest(60001))
    }

    @Test
    fun usesTheConfirmedBluetoothRateWithoutBreakingTheSharedCompatibilityMode() {
        val f = PcmFormat(192000, AudioFormat.ENCODING_PCM_32BIT)
        fun formats(mode: OutputMode, link: PcmFormat?) =
            outputFormats(mode, false, true, 0, 384000, 24, false, true, 48000, emptyList(), link)
        assertEquals(f, formats(OutputMode.AUTO, f).first())
        assertEquals(f, formats(OutputMode.AAUDIO, f).first())
        assertEquals(48000, formats(OutputMode.SHARED, f).first().rate)
        assertEquals(
            AudioFormat.ENCODING_PCM_16BIT,
            formats(OutputMode.AUTO, null).first().encoding,
        )
    }
}
