package com.tonearm.player

import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioMixerAttributes
import android.media.AudioTrack
import android.os.Build
import org.json.JSONObject
import java.nio.ByteBuffer

/** All calls run on the owning engine thread. UI readers only receive snapshots. */
internal interface PcmEndpoint {
    val backend: String
    val ac3: Boolean get() = false
    fun start()
    fun pause()
    fun flush()
    fun close()
    fun write(data: ByteBuffer): Int
    fun stats(): EndpointStats
    fun head(): Long
    val startThreshold: Int get() = 0
}

internal data class EndpointStats(
    val routes: List<AudioDeviceInfo>, val readFrames: Long, val buffer: Int, val capacity: Int, val underruns: Int?,
    val mixer: String? = null, val sharing: String = "Shared", val hardware: JSONObject? = null,
    val burst: Int? = null, val usbName: String? = null, val unityGain: Boolean? = null
)

internal class TrackEndpoint(
    private val track: AudioTrack, private val mixerDevice: AudioDeviceInfo?
) : PcmEndpoint {
    override val ac3 = track.audioFormat == AudioFormat.ENCODING_AC3
    override val backend = if (ac3) "AudioTrack · AC-3 5.1" else "AudioTrack"
    override val startThreshold get() = when {
        ac3 -> 0
        Build.VERSION.SDK_INT >= 31 -> track.startThresholdInFrames
        else -> track.bufferSizeInFrames
    }
    override fun start() = track.play()
    override fun pause() = track.pause()
    private var lastHead = 0L
    private var headEpoch = 0L
    override fun flush() {
        track.flush()
        lastHead = 0L
        headEpoch = 0L
    }
    override fun write(data: ByteBuffer) = track.write(data, data.remaining(), AudioTrack.WRITE_BLOCKING)
    override fun head(): Long {
        val current = track.playbackHeadPosition.toLong() and 0xffffffffL
        if (current < lastHead) headEpoch += 1L shl 32
        lastHead = current
        return headEpoch + current
    }

    private fun mixer(route: AudioDeviceInfo?): String? {
        if (Build.VERSION.SDK_INT < 34 || mixerDevice == null || route?.id != mixerDevice.id) return null
        val mixer = AudioBridge.manager.getPreferredMixerAttributes(AudioBridge.attributes, mixerDevice) ?: return null
        if (mixer.format.sampleRate != track.sampleRate || mixer.format.encoding != track.audioFormat ||
            mixer.format.channelMask != track.format.channelMask || mixer.format.channelIndexMask != track.format.channelIndexMask) return null
        return when (mixer.mixerBehavior) {
            AudioMixerAttributes.MIXER_BEHAVIOR_BIT_PERFECT -> "Bit-perfect"
            AudioMixerAttributes.MIXER_BEHAVIOR_DEFAULT -> "Default"
            else -> null
        }
    }

    override fun stats(): EndpointStats {
        // getRoutedDevice may report only the built-in speaker for a mirrored output.
        val routes = if (Build.VERSION.SDK_INT >= 36) track.routedDevices else listOfNotNull(track.routedDevice)
        if (ac3) return EndpointStats(routes, head(), ac3Frames(track.bufferSizeInFrames),
            ac3Frames(track.bufferCapacityInFrames), track.underrunCount, sharing = "Direct")
        return EndpointStats(routes, head(), track.bufferSizeInFrames, track.bufferCapacityInFrames, track.underrunCount,
            mixer(routes.singleOrNull()))
    }

    override fun close() {
        track.release()
        if (Build.VERSION.SDK_INT >= 34 && mixerDevice != null)
            AudioBridge.manager.clearPreferredMixerAttributes(AudioBridge.attributes, mixerDevice)
    }
}

internal object AAudioNative {
    init { System.loadLibrary("tonearm_aaudio") }
    external fun open(device: Int, rate: Int, channels: Int, format: Int, exclusive: Boolean): Long
    external fun write(handle: Long, buffer: ByteBuffer, offset: Int, size: Int): Int
    external fun readStats(handle: Long, values: LongArray)
    external fun framesRead(handle: Long): Long
    external fun start(handle: Long)
    external fun pause(handle: Long)
    external fun flush(handle: Long)
    external fun close(handle: Long)
}

private val oboeFormats = listOf(0, AudioFormat.ENCODING_PCM_16BIT, AudioFormat.ENCODING_PCM_FLOAT,
    AudioFormat.ENCODING_PCM_24BIT_PACKED, AudioFormat.ENCODING_PCM_32BIT)

internal class NativeEndpoint private constructor(private val handle: Long) : PcmEndpoint {
    companion object {
        fun open(device: Int, f: PcmFormat, channels: Int, exclusive: Boolean): NativeEndpoint? {
            val handle = AAudioNative.open(device, f.rate, channels, oboeFormats.indexOf(f.encoding), exclusive)
            return if (handle == 0L) null else NativeEndpoint(handle)
        }
    }
    private val values = LongArray(10)
    override val backend = "AAudio"
    override fun start() = AAudioNative.start(handle)
    override fun pause() = AAudioNative.pause(handle)
    override fun flush() = AAudioNative.flush(handle)
    override fun close() = AAudioNative.close(handle)
    override fun head() = AAudioNative.framesRead(handle)
    override fun write(data: ByteBuffer): Int {
        val n = AAudioNative.write(handle, data, data.position(), data.remaining())
        data.position(data.position() + n)
        return n
    }

    override fun stats(): EndpointStats {
        AAudioNative.readStats(handle, values)
        val route = AudioBridge.manager.getDevices(AudioManager.GET_DEVICES_OUTPUTS).firstOrNull { it.id.toLong() == values[0] }
        val encoding = oboeFormats.getOrNull(values[7].toInt()) ?: 0
        val hardware = if (Build.VERSION.SDK_INT >= 34 && values[6] > 0 && containerBits(encoding) > 0 && values[8] > 0)
            JSONObject().put("rate", values[6]).put("bits", containerBits(encoding)).put("channels", values[8])
                .put("floating", encoding == AudioFormat.ENCODING_PCM_FLOAT) else null
        return EndpointStats(listOfNotNull(route), values[1], values[2].toInt(), values[3].toInt(), values[4].toInt().takeIf { it >= 0 },
            sharing = if (values[5] == 1L) "Exclusive" else "Shared", hardware = hardware, burst = values[9].toInt())
    }
}
