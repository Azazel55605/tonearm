package io.github.azazel55605.tonearm

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioMixerAttributes
import android.media.AudioTrack
import android.os.Build
import android.os.SystemClock
import org.json.JSONArray
import org.json.JSONObject
import java.nio.ByteBuffer

private fun containerBits(encoding: Int) = when (encoding) {
    AudioFormat.ENCODING_PCM_16BIT -> 16
    AudioFormat.ENCODING_PCM_24BIT_PACKED -> 24
    AudioFormat.ENCODING_PCM_32BIT, AudioFormat.ENCODING_PCM_FLOAT -> 32
    else -> 0
}

/** Entry points called by the Rust engine thread. Only the application context is retained. */
object AudioBridge {
    init { System.loadLibrary("tonearm_app_lib") }

    lateinit var context: Context
        private set
    val manager: AudioManager get() = context.getSystemService(AudioManager::class.java)
    val attributes: AudioAttributes = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build()

    fun attach(context: Context) {
        if (this::context.isInitialized) return
        this.context = context.applicationContext
        nativeInit(this.context)
        manager.registerAudioDeviceCallback(object : AudioDeviceCallback() {
            override fun onAudioDevicesAdded(added: Array<AudioDeviceInfo>) = outputsChanged()
            override fun onAudioDevicesRemoved(removed: Array<AudioDeviceInfo>) = outputsChanged()
        }, null)
    }

    private external fun nativeInit(context: Context)
    private external fun outputsChanged()
    external fun control(command: String, positionMs: Long = 0)
    external fun loadArtwork(connectionEpoch: Long, id: Long): ByteArray?

    private fun usbOutputs() = manager.getDevices(AudioManager.GET_DEVICES_OUTPUTS).filter {
        it.type == AudioDeviceInfo.TYPE_USB_DEVICE || it.type == AudioDeviceInfo.TYPE_USB_HEADSET ||
            it.type == AudioDeviceInfo.TYPE_USB_ACCESSORY
    }

    fun devices(): String = JSONArray().apply {
        for (device in usbOutputs()) {
            val direct = Build.VERSION.SDK_INT >= 34 && manager.getSupportedMixerAttributes(device)
                .any { it.mixerBehavior == AudioMixerAttributes.MIXER_BEHAVIOR_BIT_PERFECT }
            put(JSONObject().put("id", "usb:${device.id}").put("name", device.productName.toString())
                .put("direct", direct))
        }
    }.toString()

    fun systemRate(): Int =
        manager.getProperty(AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE)?.toIntOrNull() ?: 48000

    private var multicast: android.net.wifi.WifiManager.MulticastLock? = null

    @Synchronized fun beginDiscovery() {
        val wifi = context.getSystemService(Context.WIFI_SERVICE) as android.net.wifi.WifiManager
        val lock = multicast ?: wifi.createMulticastLock("tonearm.discovery").also { multicast = it }
        lock.acquire()
    }

    @Synchronized fun endDiscovery() {
        multicast?.let { if (it.isHeld) it.release() }
    }

    fun deviceName(): String =
        android.provider.Settings.Global.getString(context.contentResolver, "device_name") ?: Build.MODEL

    fun open(id: String, rate: Int, bits: Int, channels: Int, floating: Boolean): PcmStream? {
        val device = if (id == "android") null else usbOutputs().firstOrNull { id == "usb:${it.id}" }
            ?: error("The selected USB output was disconnected. Choose another output.")
        var encoding = when {
            floating && bits == 32 -> AudioFormat.ENCODING_PCM_FLOAT
            !floating && bits in 1..16 -> AudioFormat.ENCODING_PCM_16BIT
            !floating && bits in 17..24 && Build.VERSION.SDK_INT >= 31 -> AudioFormat.ENCODING_PCM_24BIT_PACKED
            !floating && bits in 25..32 && Build.VERSION.SDK_INT >= 31 -> AudioFormat.ENCODING_PCM_32BIT
            else -> return null
        }
        val mask = when (channels) {
            1 -> AudioFormat.CHANNEL_OUT_MONO
            2 -> AudioFormat.CHANNEL_OUT_STEREO
            4 -> AudioFormat.CHANNEL_OUT_QUAD
            6 -> AudioFormat.CHANNEL_OUT_5POINT1
            8 -> AudioFormat.CHANNEL_OUT_7POINT1_SURROUND
            else -> return null
        }
        var preferred = false
        var track: AudioTrack? = null
        try {
            if (Build.VERSION.SDK_INT >= 34 && device != null) {
                // USB DACs often carry 24 significant bits in a 32-bit PCM container.
                val exact = manager.getSupportedMixerAttributes(device).filter {
                    val e = it.format.encoding
                    it.mixerBehavior == AudioMixerAttributes.MIXER_BEHAVIOR_BIT_PERFECT &&
                        it.format.sampleRate == rate && it.format.channelMask == mask &&
                        (e == AudioFormat.ENCODING_PCM_FLOAT) == floating && containerBits(e) >= bits
                }.minByOrNull { containerBits(it.format.encoding) }
                if (exact != null && manager.setPreferredMixerAttributes(attributes, device, exact)) {
                    encoding = exact.format.encoding
                    preferred = true
                }
            }
            val minBytes = AudioTrack.getMinBufferSize(rate, mask, encoding)
            if (minBytes <= 0) return null
            val format = AudioFormat.Builder().setSampleRate(rate).setEncoding(encoding).setChannelMask(mask).build()
            track = try {
                AudioTrack.Builder().setAudioAttributes(attributes).setAudioFormat(format)
                    .setTransferMode(AudioTrack.MODE_STREAM).setBufferSizeInBytes(minBytes).build()
            } catch (_: UnsupportedOperationException) {
                return null
            }
            if (track.sampleRate != rate || track.channelCount != channels || track.audioFormat != encoding) return null
            check(device == null || track.setPreferredDevice(device)) { "Android refused the USB route." }
            if (Build.VERSION.SDK_INT >= 31) track.setStartThresholdInFrames(1)
            track.play()
            if (Build.VERSION.SDK_INT >= 34 && preferred && device != null && !hasExactMixer(track, device)) {
                manager.clearPreferredMixerAttributes(attributes, device)
                preferred = false
            }
            return PcmStream(track, device, preferred).also { track = null; preferred = false }
        } finally {
            track?.release()
            if (Build.VERSION.SDK_INT >= 34 && device != null && preferred)
                manager.clearPreferredMixerAttributes(attributes, device)
        }
    }

    fun prepare() = PlaybackService.prepare(context)
    fun mediaEvent(json: String) = PlaybackService.update(context, JSONObject(json))

    @androidx.annotation.RequiresApi(34)
    fun hasExactMixer(track: AudioTrack, device: AudioDeviceInfo): Boolean {
        if (track.routedDevice?.id != device.id) return false
        val mixer = manager.getPreferredMixerAttributes(attributes, device) ?: return false
        return mixer.mixerBehavior == AudioMixerAttributes.MIXER_BEHAVIOR_BIT_PERFECT &&
            mixer.format.sampleRate == track.sampleRate && mixer.format.encoding == track.audioFormat &&
            mixer.format.channelMask == track.format.channelMask
    }
}

/** One streaming AudioTrack per engine output session, reused across gapless tracks. */
class PcmStream(
    private val track: AudioTrack,
    private val device: AudioDeviceInfo?,
    private val preferred: Boolean
) {
    val bits = containerBits(track.audioFormat)
    private val frameBytes = track.channelCount * (bits / 8)
    private var written = 0L
    private var checkedAt = 0L

    private fun exactMixer(): Boolean {
        return Build.VERSION.SDK_INT >= 34 && preferred && device != null && AudioBridge.hasExactMixer(track, device)
    }

    fun report(): String = JSONObject()
        .put("name", track.routedDevice?.productName?.toString() ?: "Android audio")
        .put("rate", track.sampleRate).put("channels", track.channelCount)
        .put("bits", bits)
        .put("exact", exactMixer()).toString()

    fun write(bytes: ByteArray) {
        if (device != null && SystemClock.elapsedRealtime() >= checkedAt) {
            checkedAt = SystemClock.elapsedRealtime() + 250
            check(track.routedDevice?.id == device.id) { "Android lost the selected USB route." }
            check(!preferred || exactMixer()) { "The USB mixer configuration changed. Restart playback." }
        }
        val buffer = ByteBuffer.wrap(bytes)
        while (buffer.hasRemaining()) {
            val n = track.write(buffer, buffer.remaining(), AudioTrack.WRITE_BLOCKING)
            check(n > 0) { "Android audio write failed ($n)." }
            written += n
        }
    }

    fun pause(paused: Boolean) { if (paused) track.pause() else track.play() }

    fun flush() {
        val playing = track.playState == AudioTrack.PLAYSTATE_PLAYING
        track.pause()
        track.flush()
        written = 0
        if (playing) track.play()
    }

    fun drain() {
        if (track.playState != AudioTrack.PLAYSTATE_PLAYING) return
        // playbackHeadPosition is an unsigned 32-bit frame counter. Only the buffer tail is pending.
        val end = SystemClock.elapsedRealtime() + 500L + track.bufferSizeInFrames * 1000L / track.sampleRate
        while (SystemClock.elapsedRealtime() < end) {
            val pending = (written / frameBytes - track.playbackHeadPosition.toLong()) and 0xffffffffL
            if (pending == 0L || pending > track.bufferCapacityInFrames) break
            SystemClock.sleep(4)
        }
    }

    fun close() {
        track.release()
        if (Build.VERSION.SDK_INT >= 34 && preferred && device != null)
            AudioBridge.manager.clearPreferredMixerAttributes(AudioBridge.attributes, device)
    }
}
