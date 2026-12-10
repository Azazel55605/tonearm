package io.github.azazel55605.tonearm

import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.os.SystemClock
import org.json.JSONArray
import org.json.JSONObject
import java.nio.ByteBuffer

/** The owner also supplies PCM and publishes measurements. Reading Diagnostics never touches a live handle. */
class PcmStream internal constructor(
    private val endpoint: PcmEndpoint, private val selected: AudioDeviceInfo?, format: PcmFormat,
    private val channels: Int, private val mode: String
) {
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
    private var lastWrite = 0L
    private var maxFeedGap = 0L

    private fun played() = (endpoint.head() - headBase).coerceAtLeast(0)

    private fun snapshot(stats: EndpointStats, active: Boolean): String {
        val route = stats.routes.firstOrNull { it.id == selected?.id }
            ?: stats.routes.firstOrNull { it.isBluetooth || it.isUsb } ?: stats.routes.firstOrNull()
        val frames = (stats.readFrames - headBase).coerceAtLeast(0)
        val queued = (written - frames).coerceIn(0L, stats.capacity.toLong().coerceAtLeast(0))
        return JSONObject().put("active", active).put("backend", endpoint.backend).put("mode", mode)
            .put("requested", selected?.productName?.toString() ?: "Android system output")
            .put("requestedId", selected?.id).put("routes", JSONArray().apply {
                for (d in stats.routes) put(JSONObject().put("id", d.id).put("name", d.productName.toString()))
            })
            .put("name", route?.productName?.toString() ?: "Awaiting Android route").put("deviceId", route?.id)
            .put("transport", when { route == null -> null; route.isBluetooth -> "Bluetooth"; route.isUsb -> "USB"; else -> "Android" })
            .put("rate", rate).put("bits", bits).put("channels", channels).put("floating", floating)
            .put("bluetooth", route?.isBluetooth == true).put("usbMixer", stats.mixer)
            .put("sharing", stats.sharing).put("hardware", stats.hardware).put("burstFrames", stats.burst)
            .put("bufferMs", stats.buffer * 1000L / rate).put("capacityMs", stats.capacity * 1000L / rate)
            .put("queuedMs", queued * 1000L / rate).put("underruns", stats.underruns).put("maxFeedGapMs", maxFeedGap)
            .put("writtenFrames", written).put("playedFrames", frames).toString().also { AudioBridge.lastStream = it }
    }

    fun report() = snapshot(endpoint.stats(), true)

    fun write(data: ByteBuffer, size: Int): Int {
        val start = SystemClock.elapsedRealtime()
        if (lastWrite > 0) maxFeedGap = maxOf(maxFeedGap, start - lastWrite)
        try {
            data.clear()
            data.limit(size)
            while (data.hasRemaining()) {
                val n = endpoint.write(data)
                check(n > 0 && n % frameBytes == 0) { "${endpoint.backend} audio write failed ($n)." }
                written += n / frameBytes
            }
            lastWrite = SystemClock.elapsedRealtime()
            if (lastWrite < nextCheck) return 0
            nextCheck = lastWrite + 350
            val stats = endpoint.stats()
            val routes = stats.routes.map { it.id }.toSet()
            snapshot(stats, true)
            if (routes.isNotEmpty()) {
                check(selected == null || selected.id in routes || lastWrite < routeDeadline) {
                    "Android routed audio to ${stats.routes.joinToString { it.productName }} instead of ${selected?.productName}."
                }
                if (selected != null && selected.id in routes) routeDeadline = 0
                if (firstRoutes == null) firstRoutes = routes
                else if (selected == null && routes != firstRoutes) return 2
            }
            val changed = previous == null || previousRoutes != routes ||
                previous?.mixer != stats.mixer || previous?.underruns != stats.underruns
            previousRoutes = routes
            previous = stats
            return if (changed) 1 else 0
        } catch (e: RuntimeException) {
            AudioBridge.lastError = e.message ?: e.javaClass.simpleName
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
        } finally {
            endpoint.close()
        }
    }
}
