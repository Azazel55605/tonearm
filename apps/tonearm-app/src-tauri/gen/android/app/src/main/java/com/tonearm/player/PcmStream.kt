package com.tonearm.player

import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.os.SystemClock
import org.json.JSONArray
import org.json.JSONObject
import java.nio.ByteBuffer

/** The owner also supplies PCM and publishes measurements. Reading Diagnostics never touches a live handle. */
class PcmStream internal constructor(
    private val endpoint: PcmEndpoint, private val selected: AudioDeviceInfo?, format: PcmFormat,
    private val channels: Int, private val mode: String, val precisionBits: Int = containerBits(format.encoding),
    private var wireless: BluetoothAudio.Link? = null, private val initialWirelessPcm: PcmFormat? = null,
    private val sourceRate: Int = format.rate, private val sourceBits: Int = precisionBits, private val ceiling: Int = 0
) {
    val ac3 = endpoint.ac3
    val rate = format.rate
    val bits = containerBits(format.encoding)
    val floating = format.encoding == AudioFormat.ENCODING_PCM_FLOAT
    private val frameBytes = channels * (bits / 8)
    private var written = 0L
    private var headBase = 0L
    private var playing = true
    private var nextCheck = 0L
    private var routeDeadline = SystemClock.elapsedRealtime() + 5000
    private var firstRoutes: Set<Int>? = null
    private var previousRoutes: Set<Int> = emptySet()
    private var previous: EndpointStats? = null
    private var nextWirelessCheck = 0L
    private var wirelessFormat: WirelessFormat? = null
    private var lastWrite = 0L
    private var maxFeedGap = 0L

    private fun played() = (endpoint.head() - headBase).coerceAtLeast(0)

    private fun snapshot(stats: EndpointStats, active: Boolean): String {
        val route = stats.routes.firstOrNull { it.id == selected?.id }
            ?: stats.routes.firstOrNull { it.isBluetooth || it.isUsb } ?: stats.routes.firstOrNull()
        val frames = (stats.readFrames - headBase).coerceAtLeast(0)
        val queued = (written - frames).coerceIn(0L, stats.capacity.toLong().coerceAtLeast(0))
        return JSONObject().put("active", active).put("backend", endpoint.backend).put("mode", mode)
            .put("requested", stats.usbName ?: selected?.productName?.toString() ?: "Android system output")
            .put("requestedId", selected?.id).put("routes", JSONArray().apply {
                for (d in stats.routes) put(JSONObject().put("id", d.id).put("name", d.productName.toString()))
            })
            .put("name", stats.usbName ?: route?.productName?.toString() ?: "Awaiting Android route").put("deviceId", route?.id)
            .put("transport", when { stats.usbName != null -> "USB"; route == null -> null; route.isBluetooth -> "Bluetooth"; route.isUsb -> "USB"; route.isHdmi -> "HDMI"; else -> "Android" })
            .put("outputCodec", if (ac3) "AC-3" else null)
            .put("rate", rate).put("bits", bits).put("channels", channels).put("floating", floating)
            .put("bluetooth", route?.isBluetooth == true).put("usbMixer", stats.mixer)
            .put("wireless", if (android.os.Build.VERSION.SDK_INT >= 33 && route?.isBluetooth == true) wireless?.report() else null)
            .put("usbUnityGain", stats.unityGain).put("sharing", stats.sharing).put("hardware", stats.hardware).put("burstFrames", stats.burst)
            .put("bufferMs", stats.buffer * 1000L / rate).put("capacityMs", stats.capacity * 1000L / rate)
            .put("queuedMs", queued * 1000L / rate).put("underruns", stats.underruns).put("maxFeedGapMs", maxFeedGap)
            .put("writtenFrames", written).put("playedFrames", frames).toString().also { AudioBridge.lastStream = it }
    }

    // Called on the stream owner thread. Read just the playhead for visualizer sync.
    fun queuedMs(): Long {
        val frames = (written - played()).coerceAtLeast(0L)
        val capacity = if (ac3) previous?.capacity?.toLong() else null
        return minOf(frames, capacity ?: frames) * 1000L / rate
    }

    fun report() = snapshot(endpoint.stats(), true)

    private var verifyRoute = false
    internal fun requireHeadphones() { verifyRoute = true }

    // Some mixers publish their route only after the start threshold is met.
    // Prime with silence and fail closed before writing the first music sample.
    private fun confirmHeadphones() {
        val expected = checkNotNull(selected)
        val until = SystemClock.elapsedRealtime() + 1500
        val silence = ByteBuffer.allocateDirect((rate / 100).coerceAtLeast(1) * frameBytes)
        while (true) {
            val routes = endpoint.stats().routes
            if (routes.singleOrNull()?.id == expected.id) break
            check(routes.isEmpty() && SystemClock.elapsedRealtime() < until) {
                "Android did not confirm the headphones as the only audio route."
            }
            silence.clear()
            val n = endpoint.write(silence)
            check(n > 0) { "Could not confirm the audio route." }
            written += n / frameBytes
        }
        verifyRoute = false
    }

    fun write(data: ByteBuffer, size: Int): Int {
        if (verifyRoute) confirmHeadphones()
        val start = SystemClock.elapsedRealtime()
        if (lastWrite > 0) maxFeedGap = maxOf(maxFeedGap, start - lastWrite)
        try {
            data.clear()
            data.limit(size)
            if (ac3) check(size % AC3_PACKET_BYTES == 0) { "Incomplete AC-3 packet" }
            while (data.hasRemaining()) {
                val n = endpoint.write(data)
                check(n > 0 && (ac3 || n % frameBytes == 0)) { "${endpoint.backend} audio write failed ($n)." }
                if (!ac3) written += n / frameBytes
            }
            // Direct writes may split a packet at an arbitrary byte offset.
            if (ac3) written += ac3Frames(size)
            lastWrite = SystemClock.elapsedRealtime()
            if (lastWrite < nextCheck) return 0
            nextCheck = lastWrite + 350
            val stats = endpoint.stats()
            if (ac3 && stats.routes.any { !it.isHdmi }) {
                HdmiSurround.failed("Route changed")
                return 2
            }
            val routes = stats.routes.map { it.id }.toSet()
            var codecChanged = false
            if (android.os.Build.VERSION.SDK_INT >= 33 && lastWrite >= nextWirelessCheck) {
                nextWirelessCheck = lastWrite + 1000
                val bluetooth = stats.routes.singleOrNull { it.isBluetooth && (selected == null || it.id == selected.id) }
                if (bluetooth != null) {
                    // Android may finish binding A2DP or reconnect the headphones after the first PCM write.
                    val link = BluetoothAudio.open(bluetooth,sourceRate,sourceBits,ceiling,mode != OutputMode.SHARED.key)
                    wireless = link
                    if (link != null && link.settling) {
                        link.settle(bluetooth)
                        return 2
                    }
                    if (link != null && link.pcm() != initialWirelessPcm) return 2
                    codecChanged = wirelessFormat != link?.actual
                    wirelessFormat = link?.actual
                }
            }
            snapshot(stats, true)
            if (routes.isNotEmpty()) {
                check(selected == null || selected.id in routes || lastWrite < routeDeadline) {
                    "Android routed audio to ${stats.routes.joinToString { it.productName }} instead of ${selected?.productName}."
                }
                if (selected != null && selected.id in routes) routeDeadline = 0
                if (firstRoutes == null) firstRoutes = routes
                else if (selected == null && routes != firstRoutes) return 2
            }
            val changed = codecChanged || previous == null || previousRoutes != routes ||
                previous?.unityGain != stats.unityGain || previous?.mixer != stats.mixer || previous?.underruns != stats.underruns
            previousRoutes = routes
            previous = stats
            return if (changed) 1 else 0
        } catch (e: RuntimeException) {
            AudioBridge.lastError = e.message ?: e.javaClass.simpleName
            if (ac3) {
                HdmiSurround.failed(e.message ?: e.javaClass.simpleName)
                return 2
            }
            throw e
        }
    }

    fun pause(paused: Boolean) {
        val shouldPlay = !paused
        if (playing == shouldPlay) return
        if (paused) endpoint.pause() else {
            routeDeadline = SystemClock.elapsedRealtime() + 5000
            endpoint.start()
        }
        playing = shouldPlay
        lastWrite = 0
        report()
    }

    fun flush() {
        if (playing) endpoint.pause()
        endpoint.flush()
        headBase = endpoint.head()
        written = 0
        lastWrite = 0
        maxFeedGap = 0
        nextCheck = 0
        if (playing) endpoint.start()
    }

    fun drain() {
        if (!playing || written == 0L) return
        val stats = endpoint.stats()
        val threshold = endpoint.startThreshold
        if (written < threshold && played() == 0L) {
            val silence = ByteBuffer.allocateDirect((threshold - written.toInt()) * frameBytes)
            while (silence.hasRemaining() && endpoint.write(silence) > 0) { }
        }
        val end = SystemClock.elapsedRealtime() + 500L + stats.capacity * 1000L / rate
        while (SystemClock.elapsedRealtime() < end) {
            if (played() >= written) break
            SystemClock.sleep(4)
        }
    }

    fun close() {
        try {
            val stats = endpoint.stats()
            // Android can withdraw routing info during shutdown. Keep the last observed route
            // on the explicitly labelled closed stream so a report can still identify it.
            val last = previous
            val final = if (stats.routes.isEmpty() && last != null)
                stats.copy(routes = last.routes, mixer = last.mixer) else stats
            snapshot(final, false)
        } catch (_: RuntimeException) {
            // Unplugging can invalidate the native handle before the final route probe.
            AudioBridge.lastStream = AudioBridge.lastStream?.let { JSONObject(it).put("active",false).toString() }
        } finally {
            endpoint.close()
        }
    }
}
