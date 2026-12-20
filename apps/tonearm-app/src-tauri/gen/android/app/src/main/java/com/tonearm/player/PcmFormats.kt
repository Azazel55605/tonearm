package com.tonearm.player

import android.media.AudioFormat

internal data class PcmFormat(val rate: Int, val encoding: Int)

internal val side51 = AudioFormat.CHANNEL_OUT_STEREO or AudioFormat.CHANNEL_OUT_FRONT_CENTER or
    AudioFormat.CHANNEL_OUT_LOW_FREQUENCY or AudioFormat.CHANNEL_OUT_SIDE_LEFT or AudioFormat.CHANNEL_OUT_SIDE_RIGHT

/** AudioTrack can accept 5.1 and downmix it silently. Prefer the actual PCM
 * layouts over aggregate HDMI counts, which can include compressed codecs.
 * Without a reported speaker map, let the stream-open probe decide. */
internal fun supportsSurroundPcm(masks: IntArray, counts: IntArray, channels: Int = 6): Boolean {
    if (channels != 6 && channels != 8) return false
    if (masks.isNotEmpty()) return masks.any {
        if (channels == 8) (it and AudioFormat.CHANNEL_OUT_7POINT1_SURROUND) == AudioFormat.CHANNEL_OUT_7POINT1_SURROUND
        else (it and AudioFormat.CHANNEL_OUT_5POINT1) == AudioFormat.CHANNEL_OUT_5POINT1 ||
            (it and side51) == side51
    }
    return counts.isEmpty() || counts.any { it >= channels }
}

internal fun containerBits(encoding: Int) = when (encoding) {
    AudioFormat.ENCODING_PCM_16BIT -> 16
    AudioFormat.ENCODING_PCM_24BIT_PACKED -> 24
    AudioFormat.ENCODING_PCM_32BIT, AudioFormat.ENCODING_PCM_FLOAT -> 32
    else -> 0
}

/** Keep rates and encodings paired as advertised. A USB mixer can expose different depths at each rate. */
internal fun playbackFormats(
    rate: Int, bits: Int, floating: Boolean, wideIntegers: Boolean, primaryRate: Int,
    advertised: Collection<PcmFormat>, preferDeviceModes: Boolean
): List<PcmFormat> {
    val encodings = buildList {
        add(AudioFormat.ENCODING_PCM_16BIT)
        if (wideIntegers) {
            add(AudioFormat.ENCODING_PCM_24BIT_PACKED)
            add(AudioFormat.ENCODING_PCM_32BIT)
        }
        add(AudioFormat.ENCODING_PCM_FLOAT)
    }
    fun precision(e: Int) = if (e == AudioFormat.ENCODING_PCM_FLOAT) 24 else containerBits(e)
    val encOrder = encodings.sortedWith(compareBy<Int>(
        { if (floating && it == AudioFormat.ENCODING_PCM_FLOAT) 0 else 1 },
        { (bits - precision(it)).coerceAtLeast(0) },
        { if (!floating && it == AudioFormat.ENCODING_PCM_FLOAT) 1 else 0 },
        { containerBits(it) }
    ))
    val pairs = advertised.filter { it.rate > 0 && it.encoding in encOrder }.distinct()
        .sortedWith(compareBy<PcmFormat>(
            { if (it.rate == rate) 0 else 1 },
            { if (maxOf(it.rate, rate) % minOf(it.rate, rate) == 0) 0 else 1 },
            { kotlin.math.abs(it.rate.toLong() - rate) },
            { encOrder.indexOf(it.encoding) }
        ))
    val sourceRate = encOrder.map { PcmFormat(rate, it) }
    val wide = encOrder.filter { precision(it) >= minOf(bits, 24) }
    val bestSource = wide.map { PcmFormat(rate, it) }
    return buildList {
        // Prefer an actual USB device mode over a shared AudioTrack that only accepts the input rate.
        if (preferDeviceModes) addAll(pairs)
        addAll(pairs.filter { it in bestSource && precision(it.encoding) >= bits })
        addAll(bestSource)
        // A shared route can accept 192 kHz PCM even if it rejects 384 kHz and
        // only lists the primary mixer. Try lower rates in the same family first.
        var fallback = rate
        while (fallback % 2 == 0 && fallback / 2 >= 44100) {
            fallback /= 2
            addAll(wide.map { PcmFormat(fallback, it) })
        }
        addAll(pairs)
        addAll(sourceRate)
        addAll(encOrder.map { PcmFormat(primaryRate, it) })
    }.distinct()
}

internal enum class OutputMode(val key: String) {
    AUTO("auto"), SHARED("shared"), HIRES("hires"), AAUDIO("aaudio");

    companion object {
        fun from(key: String) = entries.first { it.key == key }
    }
}

internal fun outputFormats(
    mode: OutputMode, usb: Boolean, bluetooth: Boolean, maxRate: Int,
    rate: Int, bits: Int, floating: Boolean, wideIntegers: Boolean, primary: Int, advertised: Collection<PcmFormat>,
    wirelessPcm: PcmFormat? = null
): List<PcmFormat> {
    // A Bluetooth audio profile describes the endpoint. Feeding packed high-rate PCM to a
    // shared AudioTrack can succeed even on Android implementations that then render silence.
    val shared = listOf(primary, 48000, 44100).filter { it == 48000 || it == 44100 }
        .distinct().map { PcmFormat(it, AudioFormat.ENCODING_PCM_16BIT) }
    if (mode == OutputMode.SHARED) return shared
    if (bluetooth && wirelessPcm != null && (maxRate == 0 || wirelessPcm.rate <= maxRate)) {
        // Float is a widely supported Android input for 24-bit precision. Keep a safe mixer fallback.
        return (listOf(wirelessPcm, PcmFormat(wirelessPcm.rate,AudioFormat.ENCODING_PCM_FLOAT)) + shared).distinct()
    }
    if (mode == OutputMode.AUTO && !usb) return shared
    val candidates = playbackFormats(rate, bits, floating, wideIntegers, primary, advertised, usb || bluetooth)
    val formats = if (bluetooth) {
        if (mode == OutputMode.AAUDIO) shared else candidates.filter { it in advertised } + shared
    } else candidates
    return formats.distinct().filter { maxRate == 0 || it.rate <= maxRate }
}

internal fun playbackBufferBytes(rate: Int, frameBytes: Int, minimum: Int): Int {
    val frames = maxOf((minimum.coerceAtLeast(0) + frameBytes - 1) / frameBytes, rate * 2 / 5, 1)
    return frames * frameBytes
}
