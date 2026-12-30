package com.tonearm.player

import java.nio.ByteBuffer

/** The camera's Y plane can have a non-zero offset and omit the final row's padding. */
internal class MusicCardDecoder(
    private val decodeLuma: (ByteArray, Int, Int) -> String = AudioBridge::decodeMusicCard,
) {
    private var pixels = ByteArray(0)

    fun decode(plane: ByteBuffer, stride: Int, width: Int, height: Int): String? {
        if (width <= 0 || height <= 0 || stride < width ||
            (height - 1L) * stride + width > plane.remaining()) return null
        if (pixels.size != width * height) pixels = ByteArray(width * height)
        val frame = plane.duplicate()
        val offset = frame.position()
        repeat(height) { y ->
            frame.position(offset + y * stride)
            frame.get(pixels, y * width, width)
        }
        return decodeLuma(pixels, width, height).ifEmpty { null }
    }
}
