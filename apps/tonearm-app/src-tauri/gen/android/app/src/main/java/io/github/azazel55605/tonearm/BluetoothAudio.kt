package io.github.azazel55605.tonearm

import android.Manifest
import android.annotation.SuppressLint
import android.bluetooth.*
import android.companion.CompanionDeviceManager
import android.content.*
import android.content.pm.PackageManager
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.os.Build
import android.os.SystemClock
import androidx.annotation.RequiresApi
import androidx.core.content.ContextCompat
import java.lang.reflect.InvocationTargetException
import org.json.JSONObject

internal val btRates = listOf(44100, 48000, 88200, 96000, 176400, 192000)
internal val btBits = listOf(16, 24, 32)

private fun choices(mask: Int, values: List<Int>) = values.filterIndexed { i, _ ->
    mask and (1 shl i) != 0
}

private fun single(mask: Int, values: List<Int>) = choices(mask, values).singleOrNull()

private fun flag(value: Int?, values: List<Int>) =
    values.indexOf(value).let { if (it < 0) 0 else 1 shl it }

internal data class CodecOffer(
    val id: Long,
    val name: String,
    val rates: List<Int>,
    val depths: List<Int>,
)

internal data class WirelessFormat(val id: Long, val name: String, val rate: Int?, val bits: Int?) {
    fun json() = JSONObject().put("name", name).put("rate", rate).put("bits", bits)

    fun same(other: WirelessFormat?) =
        other != null &&
            id == other.id &&
            (rate == null || rate == other.rate) &&
            (bits == null || bits == other.bits)
}

internal fun chooseWireless(
    policy: String,
    rate: Int,
    bits: Int,
    maxRate: Int,
    current: WirelessFormat,
    offered: List<CodecOffer>,
    withdrawnRate: Int? = null,
): WirelessFormat? {
    val highest = policy == "highest"
    val limit = if (maxRate > 0) maxRate else 192000
    val candidates = offered.flatMap { codec ->
        val rates =
            codec.rates.ifEmpty { listOfNotNull(current.rate.takeIf { current.id == codec.id }) }
        val depths =
            codec.depths.ifEmpty { listOfNotNull(current.bits.takeIf { current.id == codec.id }) }
        rates
            .filter { it <= limit && (withdrawnRate == null || it < withdrawnRate) }
            .flatMap { hz ->
                depths
                    .ifEmpty { listOf(0) }
                    .map { b -> WirelessFormat(codec.id, codec.name, hz, b.takeIf { it > 0 }) }
            }
    }
    return candidates.minWithOrNull(
        compareBy<WirelessFormat>(
            { if (highest) -it.rate!! else if (it.rate == rate) 0 else 1 },
            { if (highest || maxOf(it.rate!!, rate) % minOf(it.rate, rate) == 0) 0 else 1 },
            { if (highest) 0 else kotlin.math.abs(it.rate!! - rate) },
            { if (highest) -(it.bits ?: 0) else (bits - (it.bits ?: 0)).coerceAtLeast(0) },
            { if (it.name.contains("LHDC", true) || it.name.contains("LDAC", true)) 0 else 1 },
            { if (it.id == current.id) 0 else 1 },
            { if (highest) 0 else it.bits ?: 0 },
        )
    )
}

// Back off when the stack declines a setting. Once it confirms a request, a later reversion may be
// retried.
internal class CodecRetries {
    private var attempts = 0
    private var due = 0L

    fun confirmed() {
        attempts = 0
        due = 0
    }

    fun shouldRequest(now: Long): Boolean {
        if (attempts >= 3 || now < due) return false
        due = now + (2000L shl attempts++)
        return true
    }

    val exhausted
        get() = attempts >= 3
}

@Suppress("DEPRECATION") // Android 13/14 identify codecs using the legacy integer type.
@SuppressLint("MissingPermission")
@RequiresApi(33)
internal object BluetoothAudio {
    private val context
        get() = AudioBridge.context

    private val prefs
        get() = context.getSharedPreferences("bluetooth-output", Context.MODE_PRIVATE)

    private val adapter
        get() = context.getSystemService(BluetoothManager::class.java)?.adapter

    private val companion
        get() = context.getSystemService(CompanionDeviceManager::class.java)

    private val lock = Any()
    @Volatile private var proxy: BluetoothA2dp? = null
    private var binding = false
    private var lastBind = -5000L
    private val observed = mutableMapOf<String, BluetoothCodecStatus>()
    private var session: Link? = null
    private val getter by lazy {
        runCatching {
            BluetoothA2dp::class.java.getMethod("getCodecStatus", BluetoothDevice::class.java)
        }
            .getOrNull()
    }
    private val setter by lazy {
        runCatching {
            BluetoothA2dp::class
                .java
                .getMethod(
                    "setCodecConfigPreference",
                    BluetoothDevice::class.java,
                    BluetoothCodecConfig::class.java,
                )
        }
            .getOrNull()
    }

    fun attach() {
        val actions =
            IntentFilter("android.bluetooth.a2dp.profile.action.CODEC_CONFIG_CHANGED").apply {
                addAction(BluetoothA2dp.ACTION_CONNECTION_STATE_CHANGED)
            }
        // Bluetooth is a separate system process. Only senders holding Android's Bluetooth
        // service permission may publish measurements to this receiver.
        ContextCompat.registerReceiver(
            context,
            object : BroadcastReceiver() {
                override fun onReceive(c: Context, i: Intent) {
                    val d =
                        i.getParcelableExtra(
                            BluetoothDevice.EXTRA_DEVICE,
                            BluetoothDevice::class.java,
                        ) ?: return
                    synchronized(lock) {
                        if (i.action == BluetoothA2dp.ACTION_CONNECTION_STATE_CHANGED) {
                            observed.remove(d.address)
                            if (session?.address == d.address) session = null
                        } else
                            i.getParcelableExtra(
                                    BluetoothCodecStatus.EXTRA_CODEC_STATUS,
                                    BluetoothCodecStatus::class.java,
                                )
                                ?.let { observed[d.address] = it }
                    }
                }
            },
            actions,
            Manifest.permission.BLUETOOTH_PRIVILEGED,
            null,
            ContextCompat.RECEIVER_EXPORTED,
        )
        ensureProxy()
    }

    fun permitted() =
        context.checkSelfPermission(Manifest.permission.BLUETOOTH_CONNECT) ==
            PackageManager.PERMISSION_GRANTED

    private fun ensureProxy() {
        synchronized(lock) {
            if (
                !permitted() ||
                    proxy != null ||
                    (binding && SystemClock.elapsedRealtime() - lastBind < 5000)
            )
                return
            lastBind = SystemClock.elapsedRealtime()
            binding =
                adapter?.getProfileProxy(
                    context,
                    object : BluetoothProfile.ServiceListener {
                        override fun onServiceConnected(n: Int, p: BluetoothProfile) {
                            synchronized(lock) {
                                proxy = p as BluetoothA2dp
                                binding = false
                            }
                        }

                        override fun onServiceDisconnected(n: Int) {
                            synchronized(lock) {
                                proxy = null
                                binding = false
                                observed.clear()
                                session = null
                            }
                        }
                    },
                    BluetoothProfile.A2DP,
                ) == true
        }
    }

    private fun device(route: AudioDeviceInfo): BluetoothDevice? {
        if (!permitted() || route.type != AudioDeviceInfo.TYPE_BLUETOOTH_A2DP) return null
        ensureProxy()
        val p = proxy ?: return null
        val connected = p.connectedDevices
        val address = route.address
        if (
            BluetoothAdapter.checkBluetoothAddress(address.uppercase()) &&
                address != "02:00:00:00:00:00"
        )
            return connected.firstOrNull { it.address.equals(address, true) }
        return connected.singleOrNull { it.name == route.productName.toString() }
            ?: connected.singleOrNull()
    }

    private fun associated(d: BluetoothDevice) =
        companion?.myAssociations?.any {
            it.deviceMacAddress?.toString().equals(d.address, true)
        } == true

    fun profileId(route: AudioDeviceInfo): String? = runCatching {
        device(route)?.address
    }
        .getOrNull()
        ?.let {
            "bluetooth:${java.util.UUID.nameUUIDFromBytes(it.uppercase().toByteArray(Charsets.US_ASCII))}"
        }

    fun portRecoveryMs(): Long = synchronized(lock) { session?.portRecoveryMs() ?: 0L }

    private fun policy(addr: String?) =
        if (addr == null) "system" else prefs.getString("policy.$addr", "system") ?: "system"

    fun settings(route: AudioDeviceInfo?): JSONObject {
        val eligible = route?.type == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP
        val d = if (eligible) runCatching { device(route!!) }.getOrNull() else null
        return JSONObject()
            .put("available", eligible)
            .put("device", if (eligible) d?.name ?: route?.productName?.toString() else null)
            .put("policy", policy(d?.address))
            .put("authorized", d != null && associated(d))
    }

    // Only the user-facing command can request access. Ordinary playback never opens a dialog.
    fun configure(id: String, value: String): String? {
        require(value in listOf("system", "match", "highest"))
        fun route() =
            AudioBridge.routeFor(id)?.takeIf { it.type == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP }
                ?: error("Select a connected Bluetooth music output.")
        val initial = route().id
        if (!permitted() && value != "system")
            BluetoothAccess.requestPermission()?.let {
                return it
            }
        ensureProxy()
        repeat(30) { if (proxy == null && permitted()) SystemClock.sleep(50) }
        val d =
            device(route()) ?: return "Android has not reported the connected Bluetooth headphones."
        if (value != "system" && !associated(d)) {
            BluetoothAccess.associate(d.address)?.let {
                return it
            }
            repeat(20) { if (!associated(d)) SystemClock.sleep(50) }
            if (!associated(d)) return "Android did not authorize these headphones."
        }
        if (initial != route().id || device(route())?.address != d.address)
            return "The selected headphones changed."
        if (value != "system" && (setter == null || getter == null))
            return "This Android build does not expose per-device codec control."
        prefs
            .edit()
            .apply {
                if (value == "system") remove("policy.${d.address}")
                else putString("policy.${d.address}", value)
            }
            .apply()
        prefs.edit().remove("withdrawn.${d.address}").apply()
        synchronized(lock) { session = null }
        return null
    }

    private fun id(c: BluetoothCodecConfig): Long =
        if (Build.VERSION.SDK_INT >= 35) c.extendedCodecType?.codecId ?: c.codecType.toLong()
        else c.codecType.toLong()

    private fun name(c: BluetoothCodecConfig): String {
        if (Build.VERSION.SDK_INT >= 35)
            c.extendedCodecType?.let {
                return it.codecName
            }
        return when (c.codecType) {
            0 -> "SBC"
            1 -> "AAC"
            2 -> "aptX"
            3 -> "aptX HD"
            4 -> "LDAC"
            else -> "Codec ${c.codecType}"
        }
    }

    private fun active(c: BluetoothCodecConfig) =
        WirelessFormat(
            id(c),
            name(c),
            single(c.sampleRate, btRates),
            single(c.bitsPerSample, btBits),
        )

    private fun request(
        p: BluetoothA2dp,
        d: BluetoothDevice,
        cap: BluetoothCodecConfig,
        cur: BluetoothCodecConfig,
        want: WirelessFormat,
    ) {
        val b = BluetoothCodecConfig.Builder()
        if (Build.VERSION.SDK_INT >= 35 && cap.extendedCodecType != null)
            b.setExtendedCodecType(cap.extendedCodecType)
        else b.setCodecType(cap.codecType)
        if (id(cap) == id(cur))
            b.setCodecSpecific1(cur.codecSpecific1)
                .setCodecSpecific2(cur.codecSpecific2)
                .setCodecSpecific3(cur.codecSpecific3)
                .setCodecSpecific4(cur.codecSpecific4)
        val config =
            b.setSampleRate(flag(want.rate, btRates))
                .setBitsPerSample(flag(want.bits, btBits))
                .setCodecPriority(BluetoothCodecConfig.CODEC_PRIORITY_HIGHEST)
                .build()
        checkNotNull(setter) { "Android did not expose codec control." }.invoke(p, d, config)
    }

    fun open(route: AudioDeviceInfo?, rate: Int, bits: Int, ceiling: Int, manage: Boolean): Link? {
        if (route?.type != AudioDeviceInfo.TYPE_BLUETOOTH_A2DP || !permitted()) return null
        val d = runCatching { device(route) }.getOrNull() ?: return null
        val policy = if (manage) policy(d.address) else "system"
        return synchronized(lock) {
                val existing = session
                if (
                    existing != null &&
                        existing.address == d.address &&
                        existing.rate == rate &&
                        existing.bits == bits &&
                        existing.ceiling == ceiling &&
                        existing.policy == policy
                )
                    existing
                else Link(d, rate, bits, ceiling, policy).also { session = it }
            }
            .also { it.refresh() }
    }

    class Link(
        val device: BluetoothDevice,
        val rate: Int,
        val bits: Int,
        val ceiling: Int,
        val policy: String,
    ) {
        val address
            get() = device.address

        private val retries = CodecRetries()
        private var nextRead = 0L
        @Volatile private var requestedAt = -1L
        private var settledAt = -1L
        private val withdrawnRate
            get() = prefs.getInt("withdrawn.$address", 0).takeIf { it > 0 }

        val settling
            get() = requestedAt != settledAt

        fun portRecoveryMs(): Long {
            val requested = requestedAt
            return if (requested < 0) 0
            else (requested + 2500 - SystemClock.elapsedRealtime()).coerceAtLeast(0)
        }

        private var wanted: WirelessFormat? = null
        var actual: WirelessFormat? = null
            private set

        private var offers: List<CodecOffer> = emptyList()
        private var note = "Waiting for Android to report the active codec."

        fun report() =
            JSONObject()
                .put("policy", policy)
                .put("active", actual?.json())
                .put("requested", wanted?.json())
                .put(
                    "selectable",
                    org.json.JSONArray().apply {
                        for (o in offers) put(
                            JSONObject()
                                .put("name", o.name)
                                .put("rates", org.json.JSONArray(o.rates))
                                .put("bits", org.json.JSONArray(o.depths))
                        )
                    },
                )
                .put(
                    "status",
                    withdrawnRate?.let {
                        "Android withdrew the ${it/1000} kHz route. $note"
                    } ?: note,
                )

        fun pcm(): PcmFormat? {
            val f = actual ?: return null
            val hz = f.rate ?: return null
            if (policy == "system" || (ceiling > 0 && hz > ceiling)) return null
            return PcmFormat(
                hz,
                when (f.bits) {
                    32 -> AudioFormat.ENCODING_PCM_32BIT
                    24 -> AudioFormat.ENCODING_PCM_FLOAT
                    else -> AudioFormat.ENCODING_PCM_16BIT
                },
            )
        }

        // A codec acknowledgement can arrive before Android reconfigures its audio HAL. Some
        // phones accept the radio format then withdraw the PCM port. Wait without feeding the
        // speaker, and retry lower advertised rates while the same headphones remain connected.
        fun settle(before: AudioDeviceInfo): AudioDeviceInfo {
            if (!settling) return before
            fun waitForPort(): AudioDeviceInfo? {
                val started = requestedAt
                val delay = started + 1400 - SystemClock.elapsedRealtime()
                if (delay > 0) SystemClock.sleep(delay)
                settledAt = started
                repeat(6) {
                    val ports =
                        AudioBridge.manager
                            .getDevices(android.media.AudioManager.GET_DEVICES_OUTPUTS)
                            .filter { it.type == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP }
                    val matching =
                        ports.firstOrNull { it.address.equals(address, true) }
                            ?: ports.firstOrNull {
                                it.id == before.id && it.productName == before.productName
                            }
                            ?: ports.singleOrNull { BluetoothAudio.device(it)?.address == address }
                    if (matching != null) return matching
                    SystemClock.sleep(120)
                }
                return null
            }
            waitForPort()?.let {
                nextRead = 0
                refresh()
                return it
            }
            check(proxy?.getConnectionState(device) == BluetoothProfile.STATE_CONNECTED) {
                "The headphones disconnected during codec setup."
            }
            val failed = wanted?.rate ?: error("Android withdrew the Bluetooth audio route.")
            // Only blacklist the rate that removed a working port. A missing port during recovery
            // is not evidence that the next lower rate is unsupported.
            prefs
                .edit()
                .putInt("withdrawn.$address", minOf(withdrawnRate ?: failed, failed))
                .apply()
            retries.confirmed()
            wanted = null
            nextRead = 0
            refresh()
            if (settling)
                waitForPort()?.let {
                    nextRead = 0
                    refresh()
                    return it
                }
            AudioBridge.failedWireless = report().toString()
            error(
                "Android withdrew the ${failed/1000} kHz Bluetooth route. Reconnect these headphones to use the saved lower rate. Changing the codec profile retries all rates."
            )
        }

        fun refresh() {
            val now = SystemClock.elapsedRealtime()
            if (now < nextRead) return
            nextRead = now + 1000
            try {
                val p = proxy ?: return
                val allowed = associated(device)
                val status =
                    if (allowed && getter != null)
                        getter!!.invoke(p, device) as? BluetoothCodecStatus
                    else null
                val observedStatus = status ?: synchronized(lock) { observed[address] } ?: return
                val c = observedStatus.codecConfig ?: return
                actual = active(c)
                if (policy == "system") {
                    note = "Android chooses the codec."
                    return
                }
                if (!allowed) {
                    note = "Allow these headphones in Tonearm to manage their codec."
                    return
                }
                val caps = observedStatus.codecsSelectableCapabilities
                offers = caps.map {
                    CodecOffer(
                        id(it),
                        name(it),
                        choices(it.sampleRate, btRates),
                        choices(it.bitsPerSample, btBits),
                    )
                }
                val target =
                    chooseWireless(
                        policy,
                        rate,
                        bits,
                        ceiling,
                        actual!!,
                        offers,
                        withdrawnRate,
                    )
                if (target != wanted) retries.confirmed()
                wanted = target
                if (target == null) {
                    note = "Android reported no selectable codec format for this rate limit."
                    return
                }
                if (target.same(actual)) {
                    retries.confirmed()
                    note = "Confirmed by Android."
                    return
                }
                if (retries.shouldRequest(now)) {
                    request(p, device, caps.first { id(it) == target.id }, c, target)
                    requestedAt = now
                    note = "Requested. Waiting for Android to confirm."
                } else if (retries.exhausted) note = "Android kept the reported active format."
            } catch (e: Exception) {
                val reason = (e as? InvocationTargetException)?.targetException ?: e
                note =
                    "Android could not apply the codec profile: ${reason.message ?: reason.javaClass.simpleName}"
            }
        }
    }
}
