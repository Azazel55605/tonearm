package io.github.azazel55605.tonearm

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.usb.*
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
import android.os.Build
import android.os.SystemClock
import androidx.core.content.ContextCompat
import java.nio.ByteBuffer
import java.util.UUID
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.pow
import org.json.JSONObject

internal object UsbIso {
    init {
        System.loadLibrary("tonearm_aaudio")
    }

    external fun speed(fd: Int): Int

    external fun open(
        fd: Int,
        rate: Int,
        channels: Int,
        bytes: Int,
        bits: Int,
        highSpeed: Boolean,
        endpoint: Int,
        packet: Int,
        interval: Int,
        feedback: Int,
        feedbackSize: Int,
    ): Long

    external fun start(h: Long)

    external fun pause(h: Long)

    external fun flush(h: Long)

    external fun close(h: Long)

    external fun gain(h: Long, gain: Double)

    external fun write(h: Long, data: ByteBuffer, offset: Int, bytes: Int): Int

    external fun stats(h: Long, stats: LongArray)
}

internal object UsbAudio {
    private val context
        get() = AudioBridge.context

    private val manager
        get() = context.getSystemService(UsbManager::class.java)

    private fun id(d: UsbDevice) = "usb-host:${d.vendorId}:${d.productId}:${d.deviceName}"

    private fun devices() =
        manager.deviceList.values.filter { d ->
            (0 until d.interfaceCount).any { n ->
                val i = d.getInterface(n)
                i.interfaceClass == 1 &&
                    i.interfaceSubclass == 2 &&
                    i.interfaceProtocol in listOf(0, 0x20) &&
                    (0 until i.endpointCount).any { j ->
                        val ep = i.getEndpoint(j)
                        ep.direction == UsbConstants.USB_DIR_OUT &&
                            ep.type == UsbConstants.USB_ENDPOINT_XFER_ISOC
                    }
            }
        }

    fun outputs(): List<AttachedOutput> =
        devices().map { d ->
            val address = id(d)
            val model = "usb:${d.vendorId}:${d.productId}"
            val granted = manager.hasPermission(d)
            val serial =
                if (granted) runCatching { d.serialNumber }.getOrNull()?.takeIf { it.isNotBlank() }
                else null
            val profile =
                serial?.let { "$model:${UUID.nameUUIDFromBytes(it.toByteArray())}" } ?: model
            AttachedOutput(
                address,
                d.productName ?: "USB audio device",
                profile,
                address,
                direct = true,
                usbHost = true,
                granted = granted,
                fallbackProfile = model,
            )
        }

    private fun device(id: String) =
        devices().firstOrNull { id(it) == id } ?: error("The selected USB DAC is disconnected.")

    private val pendingAccess = ConcurrentHashMap<String, CompletableFuture<String?>>()

    fun cancelPending() {
        pendingAccess.values.forEach { it.complete("USB authorization closed.") }
    }

    fun authorize(id: String): String? {
        val d = device(id)
        if (manager.hasPermission(d)) return null
        val result = CompletableFuture<String?>()
        val prior = pendingAccess.putIfAbsent(id, result)
        // Both manual and automatic requests wait on workers. Consent may take as long as the user
        // needs.
        val error =
            if (prior != null) prior.get()
            else
                try {
                    requestAccess(d, result)
                } catch (e: Exception) {
                    result.completeExceptionally(e)
                    throw e
                } finally {
                    pendingAccess.remove(id, result)
                }
        return error ?: if (manager.hasPermission(d)) null else "USB access was not granted."
    }

    private fun requestAccess(d: UsbDevice, result: CompletableFuture<String?>): String? {
        val action = "${context.packageName}.USB_ACCESS.${UUID.randomUUID()}"
        val receiver =
            object : BroadcastReceiver() {
                override fun onReceive(c: Context, i: Intent) {
                    when (i.action) {
                        action -> result.complete(null)
                        UsbManager.ACTION_USB_DEVICE_DETACHED -> {
                            val removed =
                                androidx.core.content.IntentCompat.getParcelableExtra(
                                    i,
                                    UsbManager.EXTRA_DEVICE,
                                    UsbDevice::class.java,
                                )
                            if (removed?.deviceName == d.deviceName)
                                result.complete("The USB DAC was disconnected.")
                        }
                    }
                }
            }
        val pending =
            PendingIntent.getBroadcast(
                context,
                0,
                Intent(action).setPackage(context.packageName),
                PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_ONE_SHOT,
            )
        ContextCompat.registerReceiver(
            context,
            receiver,
            IntentFilter(action).apply { addAction(UsbManager.ACTION_USB_DEVICE_DETACHED) },
            ContextCompat.RECEIVER_NOT_EXPORTED,
        )
        return try {
            when {
                !manager.deviceList.containsKey(d.deviceName) ->
                    result.complete("The USB DAC was disconnected.")
                manager.hasPermission(d) -> result.complete(null)
                !result.isDone -> manager.requestPermission(d, pending)
            }
            result.get()
        } finally {
            pending.cancel()
            context.unregisterReceiver(receiver)
        }
    }

    private data class Candidate(val mode: UsbAlt, val rate: Int, val clock: UsbClock?)

    fun open(id: String, rate: Int, bits: Int, channels: Int, ceiling: Int): PcmStream {
        val d = device(id)
        check(manager.hasPermission(d)) {
            "Select the USB exclusive output and allow access to the DAC."
        }
        val c = manager.openDevice(d) ?: error("Android could not open the USB DAC.")
        val claimed = mutableListOf<UsbInterface>()
        var streamInterface: UsbInterface? = null
        var zero: UsbInterface? = null
        var handedOff = false
        try {
            val current = ByteArray(1)
            check(c.controlTransfer(0x80, 8, 0, 0, current, 1, 500) == 1) {
                "Cannot read the active USB configuration."
            }
            val configuration =
                (0 until d.configurationCount).map(d::getConfiguration).first {
                    it.id == current.u(0)
                }
            val interfaces = (0 until configuration.interfaceCount).map(configuration::getInterface)
            val layout = UsbAudioLayout.parse(c.rawDescriptors, configuration.id)
            val modes = layout.modes.filter { it.channels == channels }
            check(modes.isNotEmpty()) {
                "No supported USB Audio Class 1/2 PCM playback interface for $channels channels."
            }
            val speed = UsbIso.speed(c.fileDescriptor)
            check(speed in 2..6) { "Android did not report a supported USB bus speed." }
            val high = speed >= 3
            val candidates = mutableListOf<Candidate>()
            val ranges = mutableMapOf<Pair<Int, Int>, List<UsbRateRange>>()
            // Class requests address the AudioControl interface. Claim only the function being
            // probed.
            val selectors = mutableMapOf<Pair<Int, Int>, Int?>()
            for (m in modes) {
                val clock =
                    if (m.uac2) {
                        val ac =
                            interfaces.firstOrNull {
                                it.id == m.control && it.alternateSetting == 0
                            } ?: continue
                        if (claimed.none { it.id == ac.id }) {
                            if (!c.claimInterface(ac, true)) continue
                            claimed.add(ac)
                        }
                        layout.clock(m) { selector ->
                            val key = m.control to selector
                            if (key !in selectors)
                                selectors[key] =
                                    c.readClass(1, 0x100, selector * 256 + m.control, 1)?.u(0)
                            selectors[key]
                        } ?: continue
                    } else null
                val supported =
                    if (clock == null) m.rates
                    else
                        ranges.getOrPut(m.control to clock.id) {
                            clockRates(c, clock.id * 256 + m.control, clock.writable)
                        }
                for (hz in rankedUsbRates(rate, ceiling, supported)) {
                    val ticks = if (high) 8000 else 1000
                    val frames = (hz.toLong() * (1 shl (m.out.interval - 1)) + ticks - 1) / ticks
                    if (frames * m.bytes * channels <= m.out.packetBytes)
                        candidates.add(Candidate(m, hz, clock))
                }
            }
            val order =
                compareBy<Candidate>(
                    { if (it.rate == rate) 0 else 1 },
                    { if (maxOf(it.rate, rate) % minOf(it.rate, rate) == 0) 0 else 1 },
                    { kotlin.math.abs(it.rate - rate) },
                    { (bits - it.mode.bits).coerceAtLeast(0) },
                    { -it.mode.bits },
                    { it.mode.bytes },
                )
            var failure = "The DAC did not advertise a usable PCM clock rate."
            val refusedClocks = mutableSetOf<Triple<Int, Int, Int>>()
            val started = SystemClock.elapsedRealtime()
            for ((m, hz, clock) in candidates.sortedWith(order)) {
                if (SystemClock.elapsedRealtime() - started > 4000) break
                val setting = clock?.let { Triple(m.control, it.id, hz) }
                if (setting in refusedClocks) continue
                val alt =
                    interfaces.firstOrNull { it.id == m.iface && it.alternateSetting == m.alt }
                        ?: continue
                val off =
                    interfaces.firstOrNull { it.id == m.iface && it.alternateSetting == 0 }
                        ?: continue
                if (streamInterface?.id != m.iface) {
                    streamInterface?.let {
                        c.releaseInterface(it)
                        claimed.remove(it)
                    }
                    streamInterface = null
                    if (!c.claimInterface(off, true)) {
                        failure = "The USB streaming interface is busy."
                        continue
                    }
                    streamInterface = off
                    claimed.add(off)
                }
                zero = off
                if (!c.setInterface(off)) {
                    failure = "The DAC refused its idle interface."
                    continue
                }
                if (clock != null && !configureClock(c, m.control, clock, hz)) {
                    setting?.let(refusedClocks::add)
                    failure = "The USB clock did not confirm $hz Hz."
                    continue
                }
                if (!c.setInterface(alt)) {
                    failure = "The DAC refused USB interface ${m.iface}/${m.alt}."
                    continue
                }
                if (clock != null && !configureClock(c, m.control, clock, hz)) {
                    failure = "The DAC changed its clock after selecting the streaming interface."
                    continue
                }
                if (!m.uac2 && m.rateControl && !configureEndpointRate(c, m.out.address, hz)) {
                    failure = "The USB endpoint did not confirm $hz Hz."
                    continue
                }
                if (
                    !m.uac2 &&
                        !m.rateControl &&
                        (m.rates.size != 1 || m.rates.single().min != m.rates.single().max)
                ) {
                    failure = "The DAC lists multiple rates without a selectable clock."
                    continue
                }
                val format =
                    PcmFormat(
                        hz,
                        when (m.bytes) {
                            2 -> AudioFormat.ENCODING_PCM_16BIT
                            3 -> AudioFormat.ENCODING_PCM_24BIT_PACKED
                            else -> AudioFormat.ENCODING_PCM_32BIT
                        },
                    )
                val h =
                    UsbIso.open(
                        c.fileDescriptor,
                        hz,
                        channels,
                        m.bytes,
                        m.bits,
                        high,
                        m.out.address,
                        m.out.packetBytes,
                        m.out.interval,
                        m.feedback?.address ?: 0,
                        m.feedback?.packetBytes ?: 0,
                    )
                val endpoint = UsbEndpoint(c, claimed, off, h, m, d.productName ?: "USB DAC", hz)
                handedOff = true
                try {
                    endpoint.start()
                    return PcmStream(endpoint, null, format, channels, "usb", m.bits)
                } catch (e: Throwable) {
                    endpoint.close()
                    throw e
                }
            }
            error(failure)
        } finally {
            if (!handedOff) release(c, claimed, zero)
        }
    }

    private fun UsbDeviceConnection.readClass(req: Int, value: Int, index: Int, size: Int) =
        ByteArray(size).takeIf { controlTransfer(0xa1, req, value, index, it, size, 500) == size }

    private fun clockRates(
        c: UsbDeviceConnection,
        index: Int,
        writable: Boolean,
    ): List<UsbRateRange> {
        val current = c.readClass(1, 0x100, index, 4)?.le(0, 4)
        val fallback = listOfNotNull(current?.takeIf { it > 0 }?.let { UsbRateRange(it, it, 0) })
        if (!writable) return fallback
        val n = c.readClass(2, 0x100, index, 2)?.le(0, 2) ?: return fallback
        if (n !in 1..128) return fallback
        val data = c.readClass(2, 0x100, index, 2 + n * 12) ?: return fallback
        if (data.le(0, 2) != n) return fallback
        return (0 until n)
            .map {
                val p = 2 + it * 12
                UsbRateRange(data.le(p, 4), data.le(p + 4, 4), data.le(p + 8, 4))
            }
            .filter { it.min > 0 && it.max >= it.min && it.step >= 0 }
            .ifEmpty { fallback }
    }

    private fun configureClock(c: UsbDeviceConnection, ac: Int, clock: UsbClock, hz: Int): Boolean {
        val index = clock.id * 256 + ac
        fun get() = c.readClass(1, 0x100, index, 4)?.le(0, 4)
        if (get() == hz) return true
        val data = ByteArray(4) { (hz ushr (8 * it)).toByte() }
        if (!clock.writable || c.controlTransfer(0x21, 1, 0x100, index, data, 4, 500) != 4)
            return false
        repeat(5) {
            val confirmed = get() ?: return false
            if (confirmed == hz) return true
            SystemClock.sleep(10)
        }
        return false
    }

    private fun configureEndpointRate(c: UsbDeviceConnection, ep: Int, hz: Int): Boolean {
        val data = ByteArray(3) { (hz ushr (8 * it)).toByte() }
        if (c.controlTransfer(0x22, 1, 0x100, ep, data, 3, 500) != 3) return false
        return c.controlTransfer(0xa2, 0x81, 0x100, ep, data, 3, 500) == 3 && data.le(0, 3) == hz
    }

    fun release(c: UsbDeviceConnection, claimed: List<UsbInterface>, zero: UsbInterface?) {
        try {
            if (zero != null) c.setInterface(zero)
            for (i in claimed.asReversed()) c.releaseInterface(i)
        } finally {
            c.close()
        }
    }
}

private class UsbEndpoint(
    val connection: UsbDeviceConnection,
    val claimed: List<UsbInterface>,
    val off: UsbInterface,
    val handle: Long,
    val mode: UsbAlt,
    val name: String,
    val rate: Int,
) : PcmEndpoint {
    override val backend = "USB Audio Class ${if (mode.uac2) 2 else 1}"
    private val v = LongArray(3)
    private var nextVolume = 0L
    private var gain = 0.0
    private val hw =
        JSONObject()
            .put("rate", rate)
            .put("bits", mode.bits)
            .put("channels", mode.channels)
            .put("floating", false)

    private fun updateVolume() {
        val mgr = AudioBridge.manager
        val stream = AudioManager.STREAM_MUSIC
        val volume = mgr.getStreamVolume(stream)
        val max = mgr.getStreamMaxVolume(stream).coerceAtLeast(1)
        gain =
            when {
                mgr.isStreamMute(stream) || volume <= 0 -> 0.0
                volume >= max -> 1.0
                Build.VERSION.SDK_INT >= 28 -> {
                    val db = mgr.getStreamVolumeDb(stream, volume, AudioDeviceInfo.TYPE_USB_HEADSET)
                    if (db.isFinite() && db < 0) 10.0.pow(db / 20.0)
                    else (volume.toDouble() / max).pow(2)
                }
                else -> (volume.toDouble() / max).pow(2)
            }
        UsbIso.gain(handle, gain)
        nextVolume = SystemClock.elapsedRealtime() + 80
    }

    override fun start() {
        updateVolume()
        UsbIso.start(handle)
    }

    override fun pause() = UsbIso.pause(handle)

    override fun flush() = UsbIso.flush(handle)

    override fun close() {
        try {
            UsbIso.close(handle)
        } finally {
            UsbAudio.release(connection, claimed, off)
        }
    }

    override fun write(data: ByteBuffer): Int {
        if (SystemClock.elapsedRealtime() >= nextVolume) updateVolume()
        val n = UsbIso.write(handle, data, data.position(), data.remaining())
        data.position(data.position() + n)
        return n
    }

    override fun head(): Long {
        UsbIso.stats(handle, v)
        return v[0]
    }

    override fun stats(): EndpointStats {
        UsbIso.stats(handle, v)
        return EndpointStats(
            emptyList(),
            v[0],
            v[2].toInt(),
            v[2].toInt(),
            v[1].toInt(),
            sharing = "Exclusive USB",
            hardware = hw,
            usbName = name,
            unityGain = gain == 1.0,
        )
    }
}
