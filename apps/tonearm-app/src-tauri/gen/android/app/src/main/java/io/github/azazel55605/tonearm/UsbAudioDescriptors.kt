package io.github.azazel55605.tonearm

/** USB Audio Class 1/2 Type I little-endian integer playback, in the active configuration. */
internal data class UsbRateRange(val min: Int, val max: Int, val step: Int) {
    fun contains(hz: Int) = hz in min..max && (step == 0 || (hz - min) % step == 0)
}

internal data class UsbPipe(
    val address: Int,
    val attributes: Int,
    val packetBytes: Int,
    val interval: Int,
)

internal data class UsbAlt(
    val control: Int,
    val iface: Int,
    val alt: Int,
    val uac2: Boolean,
    val terminal: Int,
    val channels: Int,
    val bytes: Int,
    val bits: Int,
    val out: UsbPipe,
    val feedback: UsbPipe?,
    val rates: List<UsbRateRange>,
    val rateControl: Boolean,
)

internal data class UsbClock(val id: Int, val writable: Boolean)

internal class UsbAudioLayout {
    val modes = mutableListOf<UsbAlt>()
    private val terminals = mutableMapOf<Pair<Int, Int>, Int>()
    private val clocks = mutableMapOf<Pair<Int, Int>, UsbClock>()
    private val selectors = mutableMapOf<Pair<Int, Int>, List<Int>>()

    fun clock(mode: UsbAlt, selected: (Int) -> Int?): UsbClock? {
        var id = terminals[mode.control to mode.terminal] ?: return null
        val seen = mutableSetOf<Int>()
        while (seen.add(id)) {
            clocks[mode.control to id]?.let {
                return it
            }
            val sources = selectors[mode.control to id] ?: return null
            val index = if (sources.size == 1) 1 else selected(id) ?: return null
            id = sources.getOrNull(index - 1) ?: return null
        }
        return null
    }

    private fun control(iface: Int, d: ByteArray) {
        if (d.size < 4) return
        val key = iface to d.u(3)
        when (d.u(2)) {
            2 -> if (d.size >= 8) terminals[key] = d.u(7) // Input terminal
            3 -> if (d.size >= 9) terminals[key] = d.u(8) // Output terminal
            0x0a ->
                if (d.size >= 8 && d.u(5) and 1 != 0)
                    clocks[key] = UsbClock(key.second, d.u(5) and 3 == 3)
            0x0b ->
                if (d.size >= 7 && d.u(4) in 1..(d.size - 7))
                    selectors[key] = (0 until d.u(4)).map { d.u(5 + it) }
        }
    }

    companion object {
        fun parse(raw: ByteArray, config: Int): UsbAudioLayout {
            val result = UsbAudioLayout()
            var active = false
            var control = -1
            var group: List<Int> = emptyList()
            var iface: ByteArray? = null
            val descriptors = mutableListOf<ByteArray>()
            fun finish() {
                iface?.let { i ->
                    if (i.u(5) == 1 && i.u(6) == 2 && i.u(3) > 0) {
                        val ac = if (group.isEmpty() || i.u(2) in group) control else -1
                        parseAlt(ac, i, descriptors)?.let(result.modes::add)
                    }
                }
                iface = null
                descriptors.clear()
            }
            var p = 0
            while (p + 2 <= raw.size) {
                val n = raw.u(p)
                if (n < 2 || n > raw.size - p) break
                val d = raw.copyOfRange(p, p + n)
                p += n
                when (d.u(1)) {
                    2 -> {
                        finish()
                        active = n >= 9 && d.u(5) == config
                        control = -1
                        group = emptyList()
                    }
                    11 ->
                        if (active && n >= 8) {
                            finish()
                            group = (d.u(2) until d.u(2) + d.u(3)).toList()
                            control = -1
                        }
                    4 -> {
                        finish()
                        if (active && n >= 9) {
                            iface = d
                            if (d.u(5) == 1 && d.u(6) == 1) control = d.u(2)
                        }
                    }
                    else ->
                        if (iface != null) {
                            val i = iface!!
                            if (i.u(5) == 1 && i.u(6) == 1 && i.u(7) == 0x20 && d.u(1) == 0x24)
                                result.control(control, d)
                            else descriptors.add(d)
                        }
                }
            }
            finish()
            return result
        }

        private fun parseAlt(ac: Int, i: ByteArray, desc: List<ByteArray>): UsbAlt? {
            val uac2 = i.u(7) == 0x20
            if (i.u(7) != 0 && !uac2 || uac2 && ac < 0) return null
            fun cs(subtype: Int) = desc.firstOrNull {
                it.size >= 4 && it.u(1) == 0x24 && it.u(2) == subtype
            }
            val general = cs(1) ?: return null
            val format = cs(2) ?: return null
            if (format.u(3) != 1) return null
            val rates = mutableListOf<UsbRateRange>()
            val channels: Int
            val bytes: Int
            val bits: Int
            if (uac2) {
                if (
                    general.size < 16 ||
                        general.u(5) != 1 ||
                        general.u(6) and 1 == 0 ||
                        format.size < 6
                )
                    return null
                channels = general.u(10)
                bytes = format.u(4)
                bits = format.u(5)
            } else {
                if (general.size < 7 || general.le(5, 2) != 1 || format.size < 8) return null
                channels = format.u(4)
                bytes = format.u(5)
                bits = format.u(6)
                val count = format.u(7)
                if (count == 0 && format.size >= 14)
                    rates.add(UsbRateRange(format.le(8, 3), format.le(11, 3), 0))
                else if (count > 0 && format.size >= 8 + count * 3)
                    repeat(count) {
                        val hz = format.le(8 + it * 3, 3)
                        rates.add(UsbRateRange(hz, hz, 0))
                    }
                if (rates.isEmpty()) return null
            }
            if (channels !in 1..32 || bytes !in 2..4 || bits !in 1..bytes * 8) return null
            val pipes =
                desc
                    .filter { it.size >= 7 && it.u(1) == 5 && it.u(3) and 3 == 1 }
                    .map {
                        val size = it.le(4, 2)
                        UsbPipe(
                            it.u(2),
                            it.u(3),
                            (size and 2047) * (1 + ((size shr 11) and 3)),
                            it.u(6),
                        )
                    }
                    .filter { it.packetBytes in 1..3072 && it.interval in 1..8 }
            val out =
                pipes.singleOrNull { it.address and 128 == 0 && it.attributes and 0x30 == 0 }
                    ?: return null
            val feedback =
                pipes.singleOrNull { it.address and 128 != 0 && it.attributes and 0x30 == 0x10 }
                    ?: pipes.singleOrNull { it.address and 128 != 0 && it.packetBytes in 3..4 }
            if (out.attributes and 12 == 4 && feedback == null)
                return null // implicit feedback needs a capture stream
            val endpoint = desc.indexOfFirst {
                it.size >= 7 && it.u(1) == 5 && it.u(2) == out.address
            }
            val rateControl =
                desc.getOrNull(endpoint + 1)?.let {
                    it.size >= 4 && it.u(1) == 0x25 && it.u(3) and 1 != 0
                } == true
            return UsbAlt(
                ac,
                i.u(2),
                i.u(3),
                uac2,
                general.u(3),
                channels,
                bytes,
                bits,
                out,
                feedback,
                rates,
                rateControl,
            )
        }
    }
}

internal fun ByteArray.u(i: Int) = this[i].toInt() and 255

internal fun ByteArray.le(i: Int, n: Int): Int =
    (0 until n).fold(0) { v, j -> v or (u(i + j) shl (8 * j)) }

internal fun rankedUsbRates(source: Int, ceiling: Int, ranges: List<UsbRateRange>): List<Int> =
    (listOf(source, 44100, 48000, 88200, 96000, 176400, 192000, 352800, 384000, 705600, 768000) +
            ranges.flatMap { listOf(it.min, it.max) })
        .distinct()
        .filter { hz ->
            hz in 8000..768000 && (ceiling == 0 || hz <= ceiling) && ranges.any { it.contains(hz) }
        }
        .sortedWith(
            compareBy(
                { if (it == source) 0 else 1 },
                { if (maxOf(it, source) % minOf(it, source) == 0) 0 else 1 },
                { kotlin.math.abs(it - source) },
            )
        )
