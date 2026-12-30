package com.tonearm.player

import java.nio.ByteBuffer
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class MusicCardDecoderTest {
    @Test fun packsOnlyLumaAndPreservesTheCameraBuffer() {
        val frame = ByteBuffer.wrap(byteArrayOf(0, 1, 2, 3, 0, 4, 5, 6))
        frame.position(1)
        val decoder = MusicCardDecoder { pixels, width, height ->
            assertArrayEquals(byteArrayOf(1, 2, 3, 4, 5, 6), pixels)
            assertEquals(3, width)
            assertEquals(2, height)
            "card"
        }
        assertEquals("card", decoder.decode(frame, 4, 3, 2))
        assertEquals(1, frame.position())
        assertNull(decoder.decode(frame, 5, 3, 2))
        assertNull(decoder.decode(frame, 2, 3, 2))
    }

    @Test fun continuesLookingWhenThereIsNoCode() {
        assertNull(MusicCardDecoder { _, _, _ -> "" }.decode(ByteBuffer.allocateDirect(6), 3, 3, 2))
    }
}
