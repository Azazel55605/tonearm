package io.github.azazel55605.tonearm

import android.content.Context
import android.media.AudioMixerAttributes
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.util.Log
import java.util.concurrent.Executors
import org.json.JSONArray
import org.json.JSONObject

/**
 * Device callbacks schedule a single inventory read. The activity and playback commands can read
 * the last complete inventory while Android reconfigures its USB audio policy.
 */
internal object AndroidOutputs {
    val handler = Handler(HandlerThread("Tonearm outputs").apply { start() }.looper)
    private val permissions = Executors.newSingleThreadExecutor()
    private val policy = OutputRouting()
    private val prefs
        get() = AudioBridge.context.getSharedPreferences("audio-output", Context.MODE_PRIVATE)

    @Volatile private var inventory = emptyList<AttachedOutput>()
    @Volatile private var foreground = false
    @Volatile
    var selected = "android"
        private set

    private var authorizing: String? = null
    private var legacy: String? = null

    private val scan = Runnable {
        val ports =
            try {
                readPorts()
            } catch (e: RuntimeException) {
                Log.w("Tonearm", "Could not read audio outputs", e)
                return@Runnable
            }
        synchronized(policy) {
            inventory = ports
            policy.update(ports)
            val previous = legacy
            if (previous != null) {
                val route = ports.find { it.id == AudioBridge.canonicalDeviceId(previous) }
                if (route != null) saveRoute(route)
                legacy = null
            }
        }
        AudioBridge.outputsChanged()
    }

    fun refresh(delay: Long = 250) {
        handler.removeCallbacks(scan)
        handler.postDelayed(scan, delay)
    }

    fun start(previous: String) {
        synchronized(policy) {
            if (!prefs.contains("lastProfile")) {
                // Older builds stored the USB bus path, which changes when a DAC is reattached.
                val usb = oldUsbProfile(previous)
                if (usb != null)
                    prefs
                        .edit()
                        .putString("lastProfile", usb)
                        .putBoolean("exclusive.$usb", true)
                        .apply()
                else legacy = previous.takeUnless { it == "android" || it == "silent" }
            }
        }
        refresh(0)
    }

    private fun oldUsbProfile(id: String): String? {
        if (!id.startsWith("usb-host:")) return null
        val parts = id.split(':', limit = 4)
        return if (parts.size == 4) "usb:${parts[1]}:${parts[2]}" else null
    }

    fun foreground(value: Boolean) {
        foreground = value
        if (value) refresh()
    }

    private fun readPorts(): List<AttachedOutput> {
        val manager = AudioBridge.manager
        val raw = UsbAudio.outputs()
        val ports = AudioBridge.outputs()
        val usbPorts = ports.filter { it.isUsb }
        val active =
            if (Build.VERSION.SDK_INT >= 33)
                manager.getAudioDevicesForAttributes(AudioBridge.attributes).map { it.id }.toSet()
            else emptySet()
        val shared = ports.map { d ->
            val name = d.productName.toString()
            val host =
                if (d.isUsb) {
                    val matches = raw.filter { it.name.equals(name, true) }
                    when {
                        matches.size == 1 &&
                            usbPorts.count { it.productName.toString().equals(name, true) } == 1 ->
                            matches.single()
                        raw.size == 1 && usbPorts.size == 1 -> raw.single()
                        else -> null
                    }
                } else null
            val direct =
                Build.VERSION.SDK_INT >= 34 &&
                    d.isUsb &&
                    runCatching {
                            manager.getSupportedMixerAttributes(d).any {
                                it.mixerBehavior == AudioMixerAttributes.MIXER_BEHAVIOR_BIT_PERFECT
                            }
                        }
                        .getOrDefault(false)
            val base = host?.fallbackProfile ?: "${d.type}:$name"
            val id = d.outputId
            val key =
                host?.profile
                    ?: if (id != d.legacyId) id
                    else if (d.isBluetooth && Build.VERSION.SDK_INT >= 33)
                        BluetoothAudio.profileId(d) ?: base
                    else base
            AttachedOutput(
                id,
                name,
                key,
                host?.connection ?: id,
                direct,
                d.id in active,
                fallbackProfile = base,
            )
        }
        return shared + raw
    }

    fun devices() =
        JSONArray()
            .apply {
                for (d in inventory) put(
                    JSONObject().put("id", d.id).put("name", d.name).put("direct", d.direct)
                )
            }
            .toString()

    // A grant can expose a serial number or Bluetooth address for the first time.
    // Keep using settings saved before the grant until the device receives its own override.
    fun profile(id: String): OutputProfile {
        val device = inventory.find { it.id == id }
        val base = device?.fallbackProfile ?: oldUsbProfile(id) ?: id
        return OutputProfile(device?.profile ?: base, base)
    }

    private fun saveRoute(d: AttachedOutput) {
        val edit = prefs.edit().putString("lastProfile", d.profile)
        if (d.id.startsWith("usb"))
            edit
                .putBoolean("exclusive.${d.profile}", d.usbHost)
                .putBoolean("exclusive.${d.fallbackProfile}", d.usbHost)
        edit.apply()
    }

    fun select(id: String, manual: Boolean) =
        synchronized(policy) {
            if (manual) {
                val d = inventory.find { it.id == id }
                require(d != null || id == "android" || id == "silent") {
                    "This output has disconnected."
                }
                policy.manual(id, inventory)
                if (d != null) saveRoute(d)
            }
            selected = id
        }

    fun automatic(current: String): String =
        synchronized(policy) {
            // A codec change can temporarily remove the A2DP port while the same headphones
            // are still connected. Let BluetoothAudio finish confirming the replacement port.
            if (
                Build.VERSION.SDK_INT >= 33 &&
                    current.startsWith("bluetooth:") &&
                    inventory.none { it.id.startsWith("bluetooth:") }
            ) {
                val wait = BluetoothAudio.portRecoveryMs()
                if (wait > 0) {
                    refresh(wait)
                    return@synchronized current
                }
            }
            val choice =
                policy.choose(current, inventory, prefs.getString("lastProfile", null)) {
                    prefs.getBoolean(
                        "exclusive.${it.profile}",
                        prefs.getBoolean("exclusive.${it.fallbackProfile}", false),
                    )
                }
            val request = choice.requestUsb
            if (
                request != null && foreground && authorizing == null && policy.shouldPrompt(request)
            ) {
                authorizing = request
                permissions.execute {
                    try {
                        UsbAudio.authorize(request)
                    } catch (e: Exception) {
                        Log.i("Tonearm", "USB authorization ended", e)
                    } finally {
                        synchronized(policy) { authorizing = null }
                        refresh(0)
                    }
                }
            }
            if (request != null && request == authorizing && current == "android") current
            else choice.id
        }
}
