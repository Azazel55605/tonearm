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

private val AudioDeviceInfo.isUsb: Boolean get() = when (type) {
    AudioDeviceInfo.TYPE_USB_DEVICE, AudioDeviceInfo.TYPE_USB_HEADSET, AudioDeviceInfo.TYPE_USB_ACCESSORY -> true
    else -> false
}
private val AudioDeviceInfo.isBluetooth: Boolean get() = when (type) {
    AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, AudioDeviceInfo.TYPE_BLE_HEADSET, AudioDeviceInfo.TYPE_BLE_SPEAKER,
    AudioDeviceInfo.TYPE_BLE_BROADCAST -> true
    else -> false
}
private val AudioDeviceInfo.outputId: String get() = (if (isUsb) "usb:" else "bluetooth:") + id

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

    private fun outputs() = manager.getDevices(AudioManager.GET_DEVICES_OUTPUTS).filter { it.isUsb || it.isBluetooth }

    fun devices(): String = JSONArray().apply {
        for (device in outputs()) {
            val direct = Build.VERSION.SDK_INT >= 34 && device.isUsb && manager.getSupportedMixerAttributes(device)
                .any { it.mixerBehavior == AudioMixerAttributes.MIXER_BEHAVIOR_BIT_PERFECT }
            put(JSONObject().put("id", device.outputId).put("name", device.productName.toString())
                .put("direct", direct))
        }
    }.toString()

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
        if (rate <= 0 || bits !in 1..32) return null
        val selected = if (id == "android") null else outputs().firstOrNull { it.outputId == id }
            ?: error("The selected audio output was disconnected. Choose another output.")
        val device = selected ?: if (Build.VERSION.SDK_INT >= 33)
            manager.getAudioDevicesForAttributes(attributes).singleOrNull() else null
        val mask = when (channels) {
            1 -> AudioFormat.CHANNEL_OUT_MONO
            2 -> AudioFormat.CHANNEL_OUT_STEREO
            4 -> AudioFormat.CHANNEL_OUT_QUAD
            6 -> AudioFormat.CHANNEL_OUT_5POINT1
            8 -> AudioFormat.CHANNEL_OUT_7POINT1_SURROUND
            else -> return null
        }
        val advertised = mutableSetOf<PcmFormat>()
        if (device != null) {
            if (Build.VERSION.SDK_INT >= 31) {
                for (p in device.audioProfiles) {
                    if (p.channelMasks.isNotEmpty() && mask !in p.channelMasks) continue
                    if (p.channelMasks.isEmpty() && p.channelIndexMasks.isNotEmpty() &&
                        p.channelIndexMasks.none { Integer.bitCount(it) == channels }) continue
                    for (hz in p.sampleRates.ifEmptyRates(rate)) advertised.add(PcmFormat(hz, p.format))
                }
            } else if (device.channelCounts.isEmpty() || channels in device.channelCounts) {
                for (hz in device.sampleRates.ifEmptyRates(rate)) for (e in device.encodings)
                    advertised.add(PcmFormat(hz, e))
            }
        }
        val mixers = if (Build.VERSION.SDK_INT >= 34 && device?.isUsb == true)
            manager.getSupportedMixerAttributes(device).filter {
                it.format.channelMask == mask || (it.format.channelMask == 0 && it.format.channelCount == channels)
            }.sortedByDescending { it.mixerBehavior == AudioMixerAttributes.MIXER_BEHAVIOR_BIT_PERFECT }
            else emptyList()
        if (Build.VERSION.SDK_INT >= 34) for (m in mixers)
            advertised.add(PcmFormat(m.format.sampleRate, m.format.encoding))
        val primary = manager.getProperty(AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE)?.toIntOrNull() ?: 48000
        val formats = playbackFormats(rate, bits, floating, Build.VERSION.SDK_INT >= 31, primary, advertised, device?.isUsb == true)
        val candidates = buildList {
            if (Build.VERSION.SDK_INT >= 34) for (f in formats) {
                for (m in mixers) if (m.format.sampleRate == f.rate && m.format.encoding == f.encoding) add(f to m)
            }
            for (f in formats) add(f to null)
        }
        // This is the native engine thread, which also decodes and feeds the AudioTrack.
        try { android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_AUDIO) } catch (_: SecurityException) { }
        for (candidate in candidates) {
            val f = candidate.first
            val mixer = if (Build.VERSION.SDK_INT >= 34) candidate.second else null
            var preferred = false
            var track: AudioTrack? = null
            try {
                if (Build.VERSION.SDK_INT >= 34 && mixer != null && device != null) {
                    preferred = manager.setPreferredMixerAttributes(attributes, device, mixer)
                    if (!preferred) continue
                }
                val format = if (Build.VERSION.SDK_INT >= 34 && mixer != null) mixer.format
                    else AudioFormat.Builder().setSampleRate(f.rate).setEncoding(f.encoding).setChannelMask(mask).build()
                val minBytes = AudioTrack.getMinBufferSize(f.rate, mask, f.encoding)
                val size = playbackBufferBytes(f.rate, channels * containerBits(f.encoding) / 8,
                    minBytes, device?.let { it.isBluetooth || it.isUsb } == true)
                track = AudioTrack.Builder().setAudioAttributes(attributes).setAudioFormat(format)
                    .setTransferMode(AudioTrack.MODE_STREAM).setBufferSizeInBytes(size).build()
                if (track.sampleRate != f.rate || track.channelCount != channels || track.audioFormat != f.encoding) continue
                check(selected == null || track.setPreferredDevice(selected)) { "Android refused the selected audio route." }
                if (Build.VERSION.SDK_INT >= 31) track.setStartThresholdInFrames(
                    (f.rate / 10).coerceIn(1, track.bufferCapacityInFrames))
                track.play()
                return PcmStream(track, selected, if (preferred) device else null).also { track = null; preferred = false }
            } catch (_: UnsupportedOperationException) {
                // Some audio HALs advertise PCM formats that fail when the track is built.
            } catch (_: IllegalArgumentException) {
                // Try another advertised rate/container pair.
            } finally {
                track?.release()
                if (Build.VERSION.SDK_INT >= 34 && preferred && device != null)
                    manager.clearPreferredMixerAttributes(attributes, device)
            }
        }
        return null
    }

    private fun IntArray.ifEmptyRates(source: Int) = if (isEmpty()) intArrayOf(source) else this

    fun prepare() = PlaybackService.prepare(context)
    fun mediaEvent(json: String) = PlaybackService.update(context, JSONObject(json))

}

/** One streaming AudioTrack per engine output session, reused across gapless tracks. */
class PcmStream(
    private val track: AudioTrack,
    private val selected: AudioDeviceInfo?,
    private val mixerDevice: AudioDeviceInfo?
) {
    val rate = track.sampleRate
    val bits = containerBits(track.audioFormat)
    val floating = track.audioFormat == AudioFormat.ENCODING_PCM_FLOAT
    private val frameBytes = track.channelCount * (bits / 8)
    private var written = 0L
    private var nextCheck = 0L
    private var routeDeadline = SystemClock.elapsedRealtime() + 1500
    private var routedId: Int? = null
    private var initialRouteId: Int? = null
    private var mixerMode: String? = null
    private var underruns = 0
    private var buffer: ByteBuffer? = null

    private fun verifiedMixer(route: AudioDeviceInfo?): String? {
        if (Build.VERSION.SDK_INT < 34 || mixerDevice == null || route?.id != mixerDevice.id) return null
        val mixer = AudioBridge.manager.getPreferredMixerAttributes(AudioBridge.attributes, mixerDevice) ?: return null
        if (mixer.format.sampleRate != rate || mixer.format.encoding != track.audioFormat ||
            mixer.format.channelMask != track.format.channelMask || mixer.format.channelIndexMask != track.format.channelIndexMask) return null
        return when (mixer.mixerBehavior) {
            AudioMixerAttributes.MIXER_BEHAVIOR_BIT_PERFECT -> "Bit-perfect"
            AudioMixerAttributes.MIXER_BEHAVIOR_DEFAULT -> "Default"
            else -> null
        }
    }

    fun report(): String {
        val route = track.routedDevice
        return JSONObject().put("name", route?.productName?.toString() ?: "Android audio")
            .put("rate", rate).put("channels", track.channelCount).put("bits", bits)
            .put("bluetooth", route?.isBluetooth == true).put("usbMixer", verifiedMixer(route))
            .put("bufferMs", track.bufferSizeInFrames * 1000L / rate).put("underruns", track.underrunCount).toString()
    }

    // The Rust writer uses 0 for steady playback, 1 to refresh Signal Path and 2 to reopen a changed route.
    fun write(bytes: ByteArray, size: Int): Int {
        val view = buffer?.takeIf { it.array() === bytes } ?: ByteBuffer.wrap(bytes).also { buffer = it }
        view.clear()
        view.limit(size)
        while (view.hasRemaining()) {
            val n = track.write(view, view.remaining(), AudioTrack.WRITE_BLOCKING)
            check(n > 0) { "Android audio write failed ($n)." }
            written += n
        }
        val now = SystemClock.elapsedRealtime()
        if (now < nextCheck) return 0
        nextCheck = now + 250
        val route = track.routedDevice
        // Routing may be unavailable until the first buffered samples actually play.
        check(selected == null || route?.id == selected.id || now < routeDeadline) {
            "Android lost the selected audio route."
        }
        if (route != null) {
            if (initialRouteId == null) initialRouteId = route.id
            else if (selected == null && route.id != initialRouteId) return 2
        }
        val verified = verifiedMixer(route)
        val count = track.underrunCount
        val changed = routedId != route?.id || mixerMode != verified || count != underruns
        routedId = route?.id
        mixerMode = verified
        underruns = count
        return if (changed) 1 else 0
    }

    fun pause(paused: Boolean) {
        if (paused) track.pause() else {
            routeDeadline = SystemClock.elapsedRealtime() + 1500
            track.play()
        }
    }

    fun flush() {
        val playing = track.playState == AudioTrack.PLAYSTATE_PLAYING
        track.pause()
        track.flush()
        written = 0
        if (playing) track.play()
    }

    fun drain() {
        if (track.playState != AudioTrack.PLAYSTATE_PLAYING || written == 0L) return
        val frames = written / frameBytes
        val threshold = if (Build.VERSION.SDK_INT >= 31) track.startThresholdInFrames else track.bufferSizeInFrames
        // A short final clip can end before Android has enough frames to start. Prime only its tail.
        if (frames < threshold && track.playbackHeadPosition == 0) {
            val silence = ByteBuffer.allocate((threshold - frames.toInt()) * frameBytes)
            track.write(silence, silence.remaining(), AudioTrack.WRITE_BLOCKING)
        }
        val end = SystemClock.elapsedRealtime() + 500L + track.bufferCapacityInFrames * 1000L / rate
        while (SystemClock.elapsedRealtime() < end) {
            val pending = (frames - track.playbackHeadPosition.toLong()) and 0xffffffffL
            if (pending == 0L || pending > track.bufferCapacityInFrames) break
            SystemClock.sleep(4)
        }
    }

    fun close() {
        track.release()
        if (Build.VERSION.SDK_INT >= 34 && mixerDevice != null)
            AudioBridge.manager.clearPreferredMixerAttributes(AudioBridge.attributes, mixerDevice)
    }
}
