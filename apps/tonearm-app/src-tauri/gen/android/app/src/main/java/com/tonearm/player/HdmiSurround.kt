package com.tonearm.player

import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.os.Build
import android.os.SystemClock
import android.util.Log

/** One 32 ms syncframe at 48 kHz and 640 kbps. Android reports compressed
 * buffer capacity in bytes, while the playhead counts decoded samples. */
internal const val AC3_PACKET_BYTES = 2560
private const val AC3_RATE = 48000
internal fun ac3Frames(bytes: Int) = (bytes * 1536L / AC3_PACKET_BYTES).toInt()

internal fun ac3Mask(encoding: Int, rates: IntArray, masks: IntArray): Int? {
    if (encoding != AudioFormat.ENCODING_AC3 || (rates.isNotEmpty() && AC3_RATE !in rates)) return null
    return when {
        AudioFormat.CHANNEL_OUT_5POINT1 in masks -> AudioFormat.CHANNEL_OUT_5POINT1
        side51 in masks -> side51
        else -> null
    }
}

internal val AudioDeviceInfo.isHdmi: Boolean get() = type == AudioDeviceInfo.TYPE_HDMI ||
    type == AudioDeviceInfo.TYPE_HDMI_ARC || type == AudioDeviceInfo.TYPE_HDMI_EARC

internal object HdmiSurround {
    private const val TAG = "TonearmAudio"
    @Volatile private var retryAt = 0L

    // An output that advertises AC-3 can still disappear or reject a write.
    // Let the next engine negotiation use stereo instead of reopening it forever.
    fun failed(reason: String) {
        retryAt = SystemClock.elapsedRealtime() + 10000
        Log.w(TAG, "HDMI AC-3 unavailable, falling back to stereo. $reason")
    }

    fun format(device: AudioDeviceInfo): AudioFormat? {
        if (Build.VERSION.SDK_INT < 33 || !AudioBridge.television || !device.isHdmi ||
            SystemClock.elapsedRealtime() < retryAt) return null
        return try {
            val mask = device.audioProfiles.firstNotNullOfOrNull {
                ac3Mask(it.format, it.sampleRates, it.channelMasks)
            } ?: return null
            val format = AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_AC3)
                .setSampleRate(AC3_RATE).setChannelMask(mask).build()
            val support = AudioManager.getDirectPlaybackSupport(format, AudioBridge.attributes)
            if (support == AudioManager.DIRECT_PLAYBACK_NOT_SUPPORTED) {
                Log.i(TAG, "Android declined direct AC-3 5.1 playback")
                null
            } else format
        } catch (e: RuntimeException) {
            failed(e.javaClass.simpleName)
            null
        }
    }

    fun open(device: AudioDeviceInfo, selected: AudioDeviceInfo?, mode: OutputMode): PcmStream? {
        if (Build.VERSION.SDK_INT < 33 || mode == OutputMode.AAUDIO || mode == OutputMode.SHARED) return null
        val format = format(device) ?: return null
        var track: AudioTrack? = null
        try {
            val min = AudioTrack.getMinBufferSize(AC3_RATE, format.channelMask, format.encoding)
            val size = maxOf(16, (min + AC3_PACKET_BYTES - 1) / AC3_PACKET_BYTES) * AC3_PACKET_BYTES
            val output = AudioTrack.Builder().setAudioAttributes(AudioBridge.attributes)
                .setAudioFormat(format).setTransferMode(AudioTrack.MODE_STREAM).setBufferSizeInBytes(size).build()
            track = output
            check(output.state == AudioTrack.STATE_INITIALIZED && output.audioFormat == AudioFormat.ENCODING_AC3 &&
                output.sampleRate == AC3_RATE && output.channelCount == 6) { "Unexpected direct track format" }
            if (selected != null && !output.setPreferredDevice(selected)) {
                check(AudioBridge.manager.getAudioDevicesForAttributes(AudioBridge.attributes).any { it.id == selected.id }) {
                    "Could not route the direct track to the selected HDMI device"
                }
            }
            // Some direct HALs have a fixed threshold. Never pad a compressed track with PCM.
            runCatching { output.setStartThresholdInFrames(minOf(AC3_PACKET_BYTES, output.bufferSizeInFrames)) }
            output.play()
            val stream = PcmStream(TrackEndpoint(output, null), selected,
                PcmFormat(AC3_RATE, AudioFormat.ENCODING_PCM_FLOAT), 6, mode.key)
            Log.i(TAG, "Opened HDMI AC-3 5.1 at 48000 Hz / 640 kbps on port " + device.id)
            track = null
            return stream
        } catch (e: RuntimeException) {
            failed(e.message ?: e.javaClass.simpleName)
            return null
        } finally {
            track?.release()
        }
    }
}
