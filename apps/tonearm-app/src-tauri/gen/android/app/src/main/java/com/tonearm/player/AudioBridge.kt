package com.tonearm.player

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.media.AudioAttributes
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioMixerAttributes
import android.media.AudioTrack
import android.os.Build
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import java.lang.ref.WeakReference
import org.json.JSONObject

internal val AudioDeviceInfo.isUsb: Boolean get() = when (type) {
    AudioDeviceInfo.TYPE_USB_DEVICE, AudioDeviceInfo.TYPE_USB_HEADSET, AudioDeviceInfo.TYPE_USB_ACCESSORY -> true
    else -> false
}
internal val AudioDeviceInfo.isBluetooth: Boolean get() = when (type) {
    AudioDeviceInfo.TYPE_BLUETOOTH_A2DP, AudioDeviceInfo.TYPE_BLE_HEADSET, AudioDeviceInfo.TYPE_BLE_SPEAKER,
    AudioDeviceInfo.TYPE_BLE_BROADCAST -> true
    else -> false
}
internal val AudioDeviceInfo.isWiredHeadphone: Boolean get() =
    type == AudioDeviceInfo.TYPE_WIRED_HEADPHONES || type == AudioDeviceInfo.TYPE_WIRED_HEADSET
internal val AudioDeviceInfo.legacyId get() = (if (isUsb) "usb:" else if (isWiredHeadphone) "wired:" else "bluetooth:") + id
internal val AudioDeviceInfo.outputId: String get() {
    if (Build.VERSION.SDK_INT >= 28 && type == AudioDeviceInfo.TYPE_BLUETOOTH_A2DP &&
        android.bluetooth.BluetoothAdapter.checkBluetoothAddress(address.uppercase()) && address != "02:00:00:00:00:00") {
        // Audio policy may replace the numbered port when the wireless codec changes.
        return "bluetooth:" + java.util.UUID.nameUUIDFromBytes(address.uppercase().toByteArray(Charsets.US_ASCII))
    }
    return legacyId
}

/** Entry points called by the Rust engine thread. Only the application context is retained. */
object AudioBridge {
    init { System.loadLibrary("tonearm_app_lib") }

    lateinit var context: Context
        private set
    // Known before Tauri chooses the main document, even on old WebViews.
    val television: Boolean by lazy {
        isTelevision(context.resources.configuration.uiMode,
            context.packageManager.hasSystemFeature(android.content.pm.PackageManager.FEATURE_LEANBACK))
    }
    val manager: AudioManager get() = context.getSystemService(AudioManager::class.java)
    val attributes: AudioAttributes = AudioAttributes.Builder()
        .setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build()

    @Volatile private var downloadNetwork = 0
    @Volatile private var downloadPowered = false
    fun pickMusicFolder(): String = DeviceFolders.pick(context.contentResolver)
    fun musicFolderChildren(uri: String): String = DeviceFolders.children(context.contentResolver, uri)
    fun openMusicDocument(value: String): Int =
        checkNotNull(context.contentResolver.openFileDescriptor(android.net.Uri.parse(value), "r")).detachFd()
    fun releaseMusicFolder(value: String) {
        try {
            context.contentResolver.releasePersistableUriPermission(android.net.Uri.parse(value), android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION)
        } catch (_: SecurityException) { /* The grant may already have been revoked in Settings. */ }
    }

    fun downloadWifi(): Boolean = downloadNetwork and 1 != 0
    // Rust checks the cached state between reads. Never query a system service per audio block.
    fun downloadConditions(): Int = downloadNetwork or (if (downloadPowered) 4 else 0)
    fun downloadActive(active: Boolean) = DownloadService.worker(context, active)
    fun downloadAllowed(): Boolean = DownloadService.allowed

    private fun watchDownloadNetwork() {
        val network = context.getSystemService(android.net.ConnectivityManager::class.java)
        // The default network is the one the HTTP client actually uses, including after a handover.
        fun update(c: android.net.NetworkCapabilities?) {
            val wifi = c?.hasTransport(android.net.NetworkCapabilities.TRANSPORT_WIFI) == true
            val unmetered = c?.hasCapability(android.net.NetworkCapabilities.NET_CAPABILITY_NOT_METERED) == true
            downloadNetwork = (if (wifi) 1 else 0) or (if (unmetered) 2 else 0)
        }
        update(network.getNetworkCapabilities(network.activeNetwork))
        network.registerDefaultNetworkCallback(object : android.net.ConnectivityManager.NetworkCallback() {
            override fun onAvailable(n: android.net.Network) = update(null)
            override fun onCapabilitiesChanged(n: android.net.Network, c: android.net.NetworkCapabilities) = update(c)
            override fun onLost(n: android.net.Network) = update(null)
        })
        androidx.core.content.ContextCompat.registerReceiver(context, object : android.content.BroadcastReceiver() {
            override fun onReceive(c: Context, i: android.content.Intent) {
                val status = i.getIntExtra(android.os.BatteryManager.EXTRA_STATUS, -1)
                downloadPowered = !i.getBooleanExtra(android.os.BatteryManager.EXTRA_PRESENT, true) ||
                    status == android.os.BatteryManager.BATTERY_STATUS_CHARGING ||
                    (status == android.os.BatteryManager.BATTERY_STATUS_FULL &&
                        i.getIntExtra(android.os.BatteryManager.EXTRA_PLUGGED, 0) != 0)
            }
        }, android.content.IntentFilter(android.content.Intent.ACTION_BATTERY_CHANGED),
            androidx.core.content.ContextCompat.RECEIVER_NOT_EXPORTED)
    }

    fun attach(context: Context) {
        if (this::context.isInitialized) return
        this.context = context.applicationContext
        watchDownloadNetwork()
        nativeInit(this.context, television)
        if (Build.VERSION.SDK_INT >= 33) BluetoothAudio.attach()
        val usbChanges = android.content.IntentFilter(android.hardware.usb.UsbManager.ACTION_USB_DEVICE_ATTACHED).apply {
            addAction(android.hardware.usb.UsbManager.ACTION_USB_DEVICE_DETACHED)
        }
        androidx.core.content.ContextCompat.registerReceiver(this.context, object : android.content.BroadcastReceiver() {
            override fun onReceive(c: Context, i: android.content.Intent) = AndroidOutputs.refresh()
        }, usbChanges, androidx.core.content.ContextCompat.RECEIVER_NOT_EXPORTED)
        manager.registerAudioDeviceCallback(object : AudioDeviceCallback() {
            override fun onAudioDevicesAdded(added: Array<AudioDeviceInfo>) = AndroidOutputs.refresh()
            override fun onAudioDevicesRemoved(removed: Array<AudioDeviceInfo>) = AndroidOutputs.refresh(900)
        }, AndroidOutputs.handler)
    }

    private external fun nativeInit(context: Context, television: Boolean)
    external fun outputsChanged()
    external fun sceneRequested()
    external fun musicCardChanged()
    external fun decodeMusicCard(pixels: ByteArray, width: Int, height: Int): String
    fun weatherLocation(): String = activity.get()?.weatherLocation?.read() ?: "{}"
    fun cancelWeather() { activity.get()?.let { screen -> screen.runOnUiThread { screen.weatherLocation.cancel() } } }
    fun libraryTool(data: String): String = LibraryTools.request(context, activity.get(), data)
    fun musicCard(data: String): String = MusicCards.request(activity.get(), data)
    fun takeScene(): String = SceneShortcuts.take()
    fun sceneShortcuts(json: String) = SceneShortcuts.publish(context, json)
    fun sceneUsbReady(id: String): Boolean = UsbAudio.outputs().singleOrNull { it.id == id }?.granted == true
    external fun control(command: String, positionMs: Long = 0)
    external fun carRequest(directory: String, operation: String, data: String, ticket: Long): String
    external fun carTicket(): Long
    external fun carArtwork(account: String, id: Long): ByteArray?
    external fun loadArtwork(connectionEpoch: Long, id: Long): ByteArray?

    internal fun outputs() = manager.getDevices(AudioManager.GET_DEVICES_OUTPUTS).filter { it.isUsb || it.isBluetooth || it.isWiredHeadphone }
    fun devices() = AndroidOutputs.devices()
    fun startRouting(previous: String) = AndroidOutputs.start(previous)
    fun automaticOutput(current: String) = AndroidOutputs.automatic(current)
    fun selectOutput(id: String, manual: Boolean) = AndroidOutputs.select(id, manual)
    fun refreshOutputs() = AndroidOutputs.refresh(0)

    fun authorizeUsb(id: String): String = UsbAudio.authorize(id).orEmpty()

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

    private val preferences get() = context.getSharedPreferences("audio-output", Context.MODE_PRIVATE)
    private fun mode(profile: OutputProfile) = OutputMode.from(preferences.getString("mode.${profile.key}", null)
        ?: preferences.getString("mode.${profile.fallback}", null)
        ?: preferences.getString("mode", "auto") ?: "auto")
    private fun maxRate(profile: OutputProfile) = preferences.getInt("maxRate.${profile.key}",
        preferences.getInt("maxRate.${profile.fallback}", preferences.getInt("maxRate", 0)))
    private val hasAAudio get() = Build.VERSION.SDK_INT >= 27
    @Volatile internal var lastStream: String? = null
    @Volatile internal var failedWireless: String? = null
    @Volatile internal var lastError: String? = null

    fun soundOutputKeys(id: String): String {
        if (id == "android" || id == "silent") return org.json.JSONArray(listOf(id)).toString()
        val profile = AndroidOutputs.profile(id)
        // The same DAC can have separate settings for the Android mixer and direct USB.
        val route = if (id.startsWith("usb-host:")) "exclusive" else "shared"
        return org.json.JSONArray(listOf(profile.key, profile.fallback).distinct().map { "$route:$it" }).toString()
    }

    fun settings(id: String): String {
        val profile = AndroidOutputs.profile(id)
        return JSONObject().put("mode", mode(profile).key).put("maxRate", maxRate(profile))
            .put("aaudioAvailable", hasAAudio).toString()
    }

    fun configure(id: String, key: String, ceiling: Int): Boolean {
        val next = OutputMode.from(key)
        require(next != OutputMode.AAUDIO || hasAAudio) { "AAudio needs Android 8.1 or later." }
        require(ceiling in listOf(0, 96000, 192000)) { "Unsupported PCM rate limit." }
        val profile = AndroidOutputs.profile(id)
        if (next == mode(profile) && ceiling == maxRate(profile)) return false
        preferences.edit().putString("mode.${profile.key}", next.key).putInt("maxRate.${profile.key}", ceiling).apply()
        return true
    }

    fun shareText(title: String, text: String) {
        val send = android.content.Intent(android.content.Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(android.content.Intent.EXTRA_TITLE, title)
            putExtra(android.content.Intent.EXTRA_SUBJECT, title)
            putExtra(android.content.Intent.EXTRA_TEXT, text)
        }
        context.startActivity(
            android.content.Intent.createChooser(send, title)
                .addFlags(android.content.Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }

    fun copyAudioReport(report: String) {
        context.getSystemService(ClipboardManager::class.java)
            .setPrimaryClip(ClipData.newPlainText("Tonearm audio report", report))
    }

    fun diagnostics() = JSONObject().put("settings", JSONObject(settings(AndroidOutputs.selected)))
        .put("stream", lastStream?.let { JSONObject(it) }).put("outputError", lastError)
        .put("wirelessSetup", failedWireless?.let { JSONObject(it) })
        .put("focus", PlaybackService.audioFocus)
        .put("volume", manager.getStreamVolume(AudioManager.STREAM_MUSIC))
        .put("maxVolume", manager.getStreamMaxVolume(AudioManager.STREAM_MUSIC))
        .put("muted", manager.isStreamMute(AudioManager.STREAM_MUSIC)).toString()

    // Check the physical route again after Android has settled. A generic
    // system route, multiple active routes or a different device never qualify.
    fun resumeProfile(id: String): String {
        if (id != AndroidOutputs.selected) return ""
        val profile = AndroidOutputs.profile(id).key
        if (id.startsWith("usb-host:")) {
            val dac = UsbAudio.outputs().singleOrNull { it.id == id && it.granted } ?: return ""
            return if (dac.profile == profile) "exclusive:$profile" else ""
        }
        val port = routeFor(id) ?: return ""
        if (!port.isBluetooth && !port.isUsb) return ""
        if (Build.VERSION.SDK_INT >= 33 &&
            manager.getAudioDevicesForAttributes(attributes).singleOrNull()?.id != port.id) return ""
        return "shared:$profile"
    }

    fun openGuarded(id: String, rate: Int, bits: Int, channels: Int, floating: Boolean): PcmStream? {
        check(resumeProfile(id).isNotEmpty()) { "The headphones are no longer the active output." }
        val stream = open(id, rate, bits, channels, floating) ?: return null
        if (!id.startsWith("usb-host:")) stream.requireHeadphones()
        return stream
    }

    fun open(id: String, rate: Int, bits: Int, channels: Int, floating: Boolean): PcmStream? {
        lastStream = null
        failedWireless = null
        lastError = null
        return try {
            openStream(id, rate, bits, channels, floating).also {
                if (it == null && lastError == null) lastError = "Android could not open this PCM format."
            }
        } catch (e: RuntimeException) {
            lastError = e.message ?: e.javaClass.simpleName
            throw e
        }
    }

    private val legacyRoutes = java.util.concurrent.ConcurrentHashMap<String,String>()
    internal fun routeFor(id: String): AudioDeviceInfo? {
        if (id != "android") {
            val current = outputs()
            val key = legacyRoutes[id] ?: id
            current.firstOrNull { it.outputId == key }?.let { return it }
            if (key != id) return null
            return current.firstOrNull { it.legacyId == id }?.also { if (it.outputId != id) legacyRoutes[id] = it.outputId }
        }
        if (Build.VERSION.SDK_INT < 33) return null
        val routes = manager.getAudioDevicesForAttributes(attributes)
        return routes.singleOrNull() ?: routes.filter { it.isUsb || it.isBluetooth }.singleOrNull()
    }

    fun canonicalDeviceId(id: String): String = if (id.startsWith("bluetooth:")) routeFor(id)?.outputId ?: id else id

    fun supportsSurround(id: String, channels: Int): Boolean {
        val device = routeFor(id) ?: return true
        return supportsPcm(device, channels) || (channels == 6 && HdmiSurround.format(device) != null)
    }

    private fun supportsPcm(device: AudioDeviceInfo, channels: Int): Boolean {
        if (Build.VERSION.SDK_INT >= 31) {
            val pcm = device.audioProfiles.filter {
                containerBits(it.format) > 0 && (it.channelMasks.isNotEmpty() || it.channelIndexMasks.isNotEmpty())
            }
            if (pcm.isNotEmpty()) return pcm.any {
                supportsSurroundPcm(it.channelMasks, it.channelIndexMasks.map(Integer::bitCount).toIntArray(), channels)
            }
        }
        return supportsSurroundPcm(device.channelMasks, device.channelCounts, channels)
    }

    fun bluetoothSettings(id: String): String =
        (if (Build.VERSION.SDK_INT >= 33) BluetoothAudio.settings(routeFor(id)) else JSONObject().put("available",false)).toString()

    fun configureBluetooth(id: String, policy: String): String = if (Build.VERSION.SDK_INT >= 33)
        BluetoothAudio.configure(id, policy).orEmpty() else "Codec profiles require Android 13 or later."

    private fun openStream(id: String, rate: Int, bits: Int, channels: Int, floating: Boolean): PcmStream? {
        if (rate <= 0 || bits !in 1..32) return null
        val profile = AndroidOutputs.profile(id)
        val maxRate = maxRate(profile)
        if (id.startsWith("usb-host:")) return UsbAudio.open(id, rate, bits, channels, maxRate)
        val selectedBefore = if (id == "android") null else routeFor(id)
            ?: error("The selected audio output was disconnected. Choose another output.")
        val systemRoutes = if (Build.VERSION.SDK_INT >= 33) manager.getAudioDevicesForAttributes(attributes) else emptyList()
        val system = systemRoutes.singleOrNull() ?: systemRoutes.filter { it.isUsb || it.isBluetooth }.singleOrNull()
        val before = selectedBefore ?: system
        val driver = mode(profile)
        try { android.os.Process.setThreadPriority(android.os.Process.THREAD_PRIORITY_AUDIO) } catch (_: SecurityException) { }
        if ((channels == 6 || channels == 8) && before != null && !supportsPcm(before, channels)) {
            if (channels == 8) return null
            // Do not open a shared 5.1 PCM track here. Android silently folds it
            // to stereo when the HDMI sink takes surround only as a bitstream.
            return HdmiSurround.open(before, selectedBefore, driver)
        }
        val wireless = if (Build.VERSION.SDK_INT >= 33) BluetoothAudio.open(before,rate,bits,maxRate,driver != OutputMode.SHARED) else null
        val device = if (Build.VERSION.SDK_INT >= 33 && wireless != null && before != null) wireless.settle(before) else before
        val selected = if (selectedBefore == null) null else device
        val mask = when (channels) {
            1 -> AudioFormat.CHANNEL_OUT_MONO
            2 -> AudioFormat.CHANNEL_OUT_STEREO
            4 -> AudioFormat.CHANNEL_OUT_QUAD
            6 -> if (device != null && side51 in device.channelMasks && AudioFormat.CHANNEL_OUT_5POINT1 !in device.channelMasks)
                side51 else AudioFormat.CHANNEL_OUT_5POINT1
            8 -> AudioFormat.CHANNEL_OUT_7POINT1_SURROUND
            else -> return null
        }
        val advertised = mutableSetOf<PcmFormat>()
        if (device != null && driver != OutputMode.SHARED && (driver != OutputMode.AUTO || device.isUsb)) {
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
        val mixers = if (Build.VERSION.SDK_INT >= 34 && device?.isUsb == true && driver in listOf(OutputMode.AUTO, OutputMode.HIRES))
            manager.getSupportedMixerAttributes(device).filter {
                it.format.channelMask == mask || (it.format.channelMask == 0 && it.format.channelCount == channels)
            }.sortedByDescending { it.mixerBehavior == AudioMixerAttributes.MIXER_BEHAVIOR_BIT_PERFECT }
            else emptyList()
        if (Build.VERSION.SDK_INT >= 34) for (m in mixers)
            advertised.add(PcmFormat(m.format.sampleRate, m.format.encoding))
        val primary = manager.getProperty(AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE)?.toIntOrNull() ?: 48000
        val wirelessPcm = if (Build.VERSION.SDK_INT >= 33) wireless?.pcm() else null
        val formats = outputFormats(driver, device?.isUsb == true, device?.isBluetooth == true, maxRate,
            rate, bits, floating, Build.VERSION.SDK_INT >= 31, primary, advertised, wirelessPcm)
        val candidates = buildList {
            if (Build.VERSION.SDK_INT >= 34) for (f in formats) {
                for (m in mixers) if (m.format.sampleRate == f.rate && m.format.encoding == f.encoding) add(f to m)
            }
            for (f in formats) add(f to null)
        }
        var failure: String? = null
        for (candidate in candidates) {
            val f = candidate.first
            val mixer = if (Build.VERSION.SDK_INT >= 34) candidate.second else null
            var preferred = false
            var track: AudioTrack? = null
            var endpoint: PcmEndpoint? = null
            try {
                if (driver == OutputMode.AAUDIO) {
                    endpoint = NativeEndpoint.open(selected?.id ?: 0, f, channels, device?.isUsb == true) ?: continue
                } else {
                    if (Build.VERSION.SDK_INT >= 34 && mixer != null && device != null) {
                        preferred = manager.setPreferredMixerAttributes(attributes, device, mixer)
                        if (!preferred) continue
                    }
                    val format = if (Build.VERSION.SDK_INT >= 34 && mixer != null) mixer.format
                        else AudioFormat.Builder().setSampleRate(f.rate).setEncoding(f.encoding).setChannelMask(mask).build()
                    val size = playbackBufferBytes(f.rate, channels * containerBits(f.encoding) / 8,
                        AudioTrack.getMinBufferSize(f.rate, mask, f.encoding))
                    track = AudioTrack.Builder().setAudioAttributes(attributes).setAudioFormat(format)
                        .setTransferMode(AudioTrack.MODE_STREAM).setBufferSizeInBytes(size).build()
                    if (track.sampleRate != f.rate || track.channelCount != channels || track.audioFormat != f.encoding) continue
                    if (selected != null && !track.setPreferredDevice(selected) && systemRoutes.none { it.id == selected.id })
                        error("Android refused the selected audio route.")
                    if (Build.VERSION.SDK_INT >= 31) track.setStartThresholdInFrames(
                        (f.rate / 5).coerceIn(1, track.bufferSizeInFrames.coerceAtLeast(1)))
                    endpoint = TrackEndpoint(track, if (preferred) device else null)
                    track = null
                    preferred = false
                }
                endpoint.start()
                return PcmStream(endpoint, selected, f, channels, driver.key, wireless = wireless, initialWirelessPcm = wirelessPcm,
                    sourceRate = rate, sourceBits = bits, ceiling = maxRate).also { endpoint = null }
            } catch (e: RuntimeException) {
                failure = e.message ?: e.javaClass.simpleName
            } finally {
                endpoint?.close()
                track?.release()
                if (Build.VERSION.SDK_INT >= 34 && preferred && device != null)
                    manager.clearPreferredMixerAttributes(attributes, device)
            }
        }
        lastError = "Could not open ${driver.key} on ${device?.productName ?: "the system route"}" +
            (failure?.let { " ($it)" } ?: ".")
        return null
    }

    private fun IntArray.ifEmptyRates(source: Int) = if (isEmpty()) intArrayOf(source) else this

    /** Whether Android can add the tile from the app (13+) and whether it's in Quick Settings. */
    fun tileState(): String = JSONObject()
        .put("available", Build.VERSION.SDK_INT >= 33 && context.getSystemService(android.app.StatusBarManager::class.java) != null)
        .put("added", TonearmTile.added(context)).toString()

    @Volatile private var activity = WeakReference<MainActivity>(null)
    @Volatile private var lightSurface = false
    @Volatile private var listeningRoom = false

    fun attachWindow(screen: MainActivity) {
        activity = WeakReference(screen)
        updateBars()
    }

    fun detachWindow(screen: MainActivity) {
        if (activity.get() === screen) activity.clear()
    }

    fun appearance(light: Boolean, immersive: Boolean) {
        lightSurface = light
        listeningRoom = immersive
        updateBars()
    }

    private fun updateBars() {
        val screen = activity.get() ?: return
        screen.runOnUiThread {
            if (screen !== activity.get()) return@runOnUiThread
            val window = screen.window
            val bars = WindowCompat.getInsetsController(window, window.decorView)
            bars.isAppearanceLightStatusBars = lightSurface
            bars.isAppearanceLightNavigationBars = lightSurface
            bars.systemBarsBehavior = if (listeningRoom)
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            else WindowInsetsControllerCompat.BEHAVIOR_DEFAULT
            if (listeningRoom) bars.hide(WindowInsetsCompat.Type.systemBars())
            else bars.show(WindowInsetsCompat.Type.systemBars())
        }
    }

    fun addTile() {
        if (Build.VERSION.SDK_INT < 33) return
        val manager = context.getSystemService(android.app.StatusBarManager::class.java) ?: return
        // Rust calls this on its blocking pool. Resolve the Settings command after
        // Android answers, even if the user leaves the confirmation open for a while.
        val answered = java.util.concurrent.CountDownLatch(1)
        manager.requestAddTileService(
            android.content.ComponentName(context, TonearmTile::class.java),
            context.getString(R.string.app_name),
            android.graphics.drawable.Icon.createWithResource(context, R.drawable.ic_widget_play),
            context.mainExecutor,
        ) { result ->
            if (result == android.app.StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ADDED ||
                result == android.app.StatusBarManager.TILE_ADD_REQUEST_RESULT_TILE_ALREADY_ADDED) {
                TonearmTile.setAdded(context, true)
                TonearmTile.refresh(context)
            }
            answered.countDown()
        }
        answered.await(60, java.util.concurrent.TimeUnit.SECONDS)
    }

    fun prepare() = PlaybackService.prepare(context)
    fun mediaEvent(json: String) = PlaybackService.update(context, JSONObject(json))

}
