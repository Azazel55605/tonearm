package io.github.azazel55605.tonearm

import android.media.AudioFormat.*
import org.junit.Assert.*
import org.junit.Test

class PcmFormatsTest {
    @Test fun bluetoothKeepsSourceRateAndTriesWideContainersBefore16Bit() {
        val formats = playbackFormats(192000, 24, false, true, 48000,
            listOf(PcmFormat(48000, ENCODING_PCM_16BIT)), false)
        val preferred = formats.take(3)
        assertTrue(preferred.all { it.rate == 192000 })
        assertEquals(listOf(ENCODING_PCM_24BIT_PACKED, ENCODING_PCM_32BIT, ENCODING_PCM_FLOAT),
            preferred.map { it.encoding })
    }

    @Test fun usbUsesTheAdvertisedRateAndContainerPair() {
        val full = PcmFormat(384000, ENCODING_PCM_32BIT)
        val medium = PcmFormat(96000, ENCODING_PCM_24BIT_PACKED)
        val usb = listOf(medium, full, PcmFormat(48000, ENCODING_PCM_16BIT))
        assertEquals(full, playbackFormats(384000, 24, false, true, 48000, usb, true).first())
        assertEquals(medium, playbackFormats(192000, 24, false, true, 48000, usb, true).first())
        assertEquals(medium, playbackFormats(96000, 24, false, true, 48000, usb, true).first())
    }

    @Test fun olderAndroidCanDeliver24SignificantBitsInFloatAtTheSourceRate() {
        val formats = playbackFormats(96000, 24, false, false, 48000, emptyList(), false)
        assertEquals(PcmFormat(96000, ENCODING_PCM_FLOAT), formats.first())
        assertFalse(formats.any { it.encoding == ENCODING_PCM_32BIT })
    }

    @Test fun sharedMixerTries192And96BeforeDroppingA384kSourceTo48() {
        val primary = PcmFormat(48000, ENCODING_PCM_16BIT)
        val formats = playbackFormats(384000, 32, false, true, 48000, listOf(primary), false)
        val rates = formats.filter { it.encoding == ENCODING_PCM_32BIT }.map { it.rate }
        assertEquals(listOf(384000, 192000, 96000, 48000), rates)
        assertTrue(formats.indexOf(PcmFormat(192000, ENCODING_PCM_32BIT)) < formats.indexOf(primary))
    }

    @Test fun streamBufferScalesWithPcmThroughputAndRespectsThePlatformMinimum() {
        assertEquals(57600, playbackBufferBytes(48000, 4, 1024, false))
        assertEquals(276480, playbackBufferBytes(384000, 8, -2, true))
        assertEquals(300006, playbackBufferBytes(96000, 6, 300001, true))
    }
}
