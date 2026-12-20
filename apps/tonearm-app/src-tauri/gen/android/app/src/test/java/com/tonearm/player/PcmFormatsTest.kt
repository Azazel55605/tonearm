package com.tonearm.player

import android.media.AudioFormat.*
import org.junit.Assert.*
import org.junit.Test

class PcmFormatsTest {
    @Test fun hdmiRequiresAc3At48kAndAnExplicitSixChannelLayout() {
        val rates = intArrayOf(32000, 44100, 48000)
        val masks = intArrayOf(CHANNEL_OUT_STEREO, CHANNEL_OUT_5POINT1)
        assertEquals(CHANNEL_OUT_5POINT1, ac3Mask(ENCODING_AC3, rates, masks))
        assertEquals(side51, ac3Mask(ENCODING_AC3, intArrayOf(), intArrayOf(side51)))
        assertNull(ac3Mask(ENCODING_E_AC3, rates, masks))
        assertNull(ac3Mask(ENCODING_IEC61937, rates, masks))
        assertNull(ac3Mask(ENCODING_AC3, intArrayOf(44100), masks))
        assertNull(ac3Mask(ENCODING_AC3, rates, intArrayOf(CHANNEL_OUT_STEREO)))
        assertNull(ac3Mask(ENCODING_AC3, rates, intArrayOf()))
    }

    @Test fun compressedBufferBytesUseTheDecodedPlayheadClock() {
        assertEquals(1536, ac3Frames(2560))
        assertEquals(48000, ac3Frames(80000))
        assertEquals(512, ac3Frames(16 * AC3_PACKET_BYTES) * 1000 / 48000)
    }

    @Test fun surroundNeedsPcmSpeakersWhenTheLayoutIsKnown() {
        assertFalse(supportsSurroundPcm(intArrayOf(CHANNEL_OUT_STEREO), intArrayOf(2, 6)))
        assertFalse(supportsSurroundPcm(intArrayOf(), intArrayOf(1, 2)))
        for (mask in listOf(CHANNEL_OUT_5POINT1, side51, CHANNEL_OUT_7POINT1_SURROUND)) {
            assertTrue(supportsSurroundPcm(intArrayOf(CHANNEL_OUT_STEREO, mask), intArrayOf()))
        }
        assertTrue(supportsSurroundPcm(intArrayOf(), intArrayOf(2, 6)))
        assertTrue(supportsSurroundPcm(intArrayOf(), intArrayOf()))
        assertFalse(supportsSurroundPcm(intArrayOf(CHANNEL_OUT_5POINT1, side51), intArrayOf(8), 8))
        assertTrue(supportsSurroundPcm(intArrayOf(CHANNEL_OUT_7POINT1_SURROUND), intArrayOf(), 8))
        assertFalse(supportsSurroundPcm(intArrayOf(), intArrayOf(2, 6), 8))
    }

    @Test fun sourceMatchedModesTryWideContainersBefore16Bit() {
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

    @Test fun automaticAndSharedBluetoothUseMixerPcmForSystemAndNamedRoutes() {
        val wide = PcmFormat(192000, ENCODING_PCM_32BIT)
        for (mode in listOf(OutputMode.AUTO, OutputMode.SHARED, OutputMode.AAUDIO)) {
            val formats = outputFormats(mode, false, true, 0, 384000, 32, false, true, 48000, listOf(wide))
            assertEquals(listOf(PcmFormat(48000, ENCODING_PCM_16BIT), PcmFormat(44100, ENCODING_PCM_16BIT)), formats)
        }
        val high = outputFormats(OutputMode.HIRES, false, true, 0, 384000, 32, false, true, 48000, listOf(wide))
        assertEquals(wide, high.first())
        assertFalse(high.any { it.rate == 384000 })
    }

    @Test fun usbRateLimitPreservesSupportedPairsAndLowerSourceRates() {
        val usb = listOf(96000, 192000, 384000).map { PcmFormat(it, ENCODING_PCM_24BIT_PACKED) }
        for (mode in listOf(OutputMode.AUTO, OutputMode.HIRES, OutputMode.AAUDIO)) {
            for (cap in listOf(96000, 192000)) {
                val formats = outputFormats(mode, true, false, cap, 384000, 24, false, true, 48000, usb)
                assertEquals(PcmFormat(cap, ENCODING_PCM_24BIT_PACKED), formats.first())
                assertTrue(formats.all { it.rate <= cap })
                assertEquals(96000, outputFormats(mode, true, false, cap, 96000, 24, false, true, 48000, usb).first().rate)
            }
        }
        assertEquals(48000, outputFormats(OutputMode.SHARED, true, false, 0, 384000, 32, false, true, 48000, usb).first().rate)
    }

    @Test fun streamBufferScalesWithPcmThroughputAndRespectsThePlatformMinimum() {
        assertEquals(76800, playbackBufferBytes(48000, 4, 1024))
        assertEquals(614400, playbackBufferBytes(192000, 8, -2))
        assertEquals(300006, playbackBufferBytes(96000, 6, 300001))
    }
}
