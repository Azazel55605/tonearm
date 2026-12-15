package io.github.azazel55605.tonearm

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import androidx.core.content.ContextCompat
import org.json.JSONObject
import java.util.concurrent.Executors
import java.util.concurrent.Future

/** The session and its callbacks live outside the activity. The Rust player owns the clock and queue. */
class PlaybackService : Service() {
    companion object {
        @Volatile var audioFocus = "Idle"
            private set
        private const val CHANNEL = "playback"
        private const val NOTIFICATION = 1
        private val main = Handler(Looper.getMainLooper())
        // All of this state is confined to the main looper, including service lifecycle callbacks.
        private var instance: PlaybackService? = null
        private var starting = false
        private var castMode: String? = null
        private var receiver: ReceiverVolume? = null
        internal fun receiverKey(event: android.view.KeyEvent): Boolean =
            receiver?.key(event) == true

        private fun remoteOutput(output: JSONObject?) {
            val id = output?.getString("sessionId")
            val level = output?.getInt("level") ?: 0
            val muted = output?.takeUnless { it.isNull("muted") }?.getBoolean("muted")
            val old = receiver
            if (old != null && id == old.id) {
                old.muted = muted
                old.currentVolume = level
                return
            }
            receiver = id?.let { ReceiverVolume(it, level, muted) }
            instance?.routeVolume()
        }
        private var state = "stopped"
        private var title = "Tonearm"
        private var artist = ""
        private var album = ""
        private var duration = 0L
        private var position = 0L
        private data class Cover(val connection: Long, val id: Long)
        private val artworkLoader = Executors.newSingleThreadExecutor()
        private var artworkJob: Future<*>? = null
        private var cover: Cover? = null
        private var bitmap: Bitmap? = null
        private var widgetArt: WidgetArt? = null
        private var hasTrack = false
        private var heart: Heart? = null
        private var shuffle = false
        private var sleepTimer = false
        private var signal = WidgetSignal.read(null)

        // The widget follows the player, not the service: a restored, paused queue has a track
        // before anything has started the service.
        internal fun widgetState(): WidgetPlayback? =
            if (state == "stopped" || !hasTrack) null else
                WidgetPlayback(title, artist, album, widgetArt, state == "playing" || state == "loading", signal)

        private var widgetShown = false
        private var lastWidget: WidgetPlayback? = null

        private fun publishWidget(context: Context) {
            val now = widgetState()
            if (widgetShown && now == lastWidget) return
            widgetShown = true
            if (now?.title != lastWidget?.title || now?.playing != lastWidget?.playing) {
                TonearmTile.refresh(context.applicationContext)
            }
            lastWidget = now
            TonearmWidget.update(context.applicationContext, now)
        }

        internal fun openApp(context: Context): PendingIntent = PendingIntent.getActivity(context, 0,
            Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)

        internal fun controlIntent(context: Context, command: String): PendingIntent {
            val intent = Intent(context, PlaybackService::class.java).setAction(command)
            return if (Build.VERSION.SDK_INT >= 26) PendingIntent.getForegroundService(context, 0, intent, PendingIntent.FLAG_IMMUTABLE)
            else PendingIntent.getService(context, 0, intent, PendingIntent.FLAG_IMMUTABLE)
        }

        private fun changeCover(context: Context, next: Cover?) {
            if (next == cover && (next == null || bitmap != null || artworkJob != null)) return
            artworkJob?.cancel(false)
            artworkJob = null
            cover = next
            bitmap = null
            widgetArt = null
            if (next == null) return
            artworkJob = artworkLoader.submit {
                val bytes = AudioBridge.loadArtwork(next.connection, next.id)
                val image = bytes?.let { TonearmWidget.artwork(it) }
                val art = image?.let { WidgetArt.of(context.applicationContext, it) }
                main.post {
                    if (cover == next) {
                        artworkJob = null
                        bitmap = image
                        widgetArt = art
                        instance?.metadata()
                        publishWidget(context)
                        if (state != "stopped") instance?.notifyPlayer()
                    }
                }
            }
        }

        private fun start(context: Context) {
            if (instance != null || starting) return
            starting = true
            try {
                ContextCompat.startForegroundService(context, Intent(context, PlaybackService::class.java))
            } catch (e: IllegalStateException) {
                starting = false
                AudioBridge.control("pause")
                android.util.Log.w("Tonearm", "Android refused background playback", e)
            }
        }

        // Called on a user play request, before the network stream has to open.
        fun prepare(context: Context) {
            main.post {
                if (state == "playing" && instance != null) return@post
                state = "loading"
                start(context)
                instance?.refresh()
                publishWidget(context)
            }
        }

        fun update(context: Context, event: JSONObject) {
            main.post {
                when (event.getString("type")) {
                    "track" -> {
                        hasTrack = true
                        heart = null
                        shuffle = event.optBoolean("shuffle", shuffle)
                        signal = WidgetSignal.read(event.optJSONObject("signal"))
                        title = event.optString("title", "Tonearm")
                        artist = event.optString("artist")
                        album = event.optString("album")
                        duration = event.optLong("durationMs")
                        position = 0L
                        changeCover(context, if (event.isNull("artworkId")) null else
                            Cover(event.getLong("connectionEpoch"), event.getLong("artworkId")))
                        instance?.metadata()
                        instance?.refresh()
                        publishWidget(context)
                    }
                    "state" -> {
                        castMode = if (event.isNull("castMode")) null else event.getString("castMode")
                        state = event.getString("state")
                        if (castMode == null || state == "stopped") remoteOutput(null)
                        if (state == "stopped") {
                            hasTrack = false
                            heart = null
                            changeCover(context, null)
                        }
                        if (state == "playing") start(context)
                        instance?.refresh()
                        publishWidget(context)
                    }
                    "castVolume" -> remoteOutput(event.optJSONObject("output"))
                    "signal" -> {
                        val next = WidgetSignal.read(event.optJSONObject("signal"))
                        if (next == signal) return@post
                        signal = next
                        publishWidget(context)
                        if (state != "stopped") instance?.notifyPlayer()
                    }
                    "sleep" -> {
                        sleepTimer = event.optBoolean("active")
                        // Give a shared receiver time to acknowledge Pause and one retry
                        // before releasing the timer's wake lock.
                        if (sleepTimer) instance?.updateWakeLock()
                        else main.postDelayed({ instance?.updateWakeLock() }, 10_000)
                    }
                    "favourite" -> {
                        heart = Heart.read(event.optJSONObject("heart")?.let { it::optBoolean })
                        instance?.refreshActions()
                    }
                    "modes" -> {
                        shuffle = event.optBoolean("shuffle")
                        instance?.refreshActions()
                    }
                    "position" -> {
                        position = event.getLong("ms")
                        instance?.publishPosition()
                    }
                }
            }
        }
    }

    private lateinit var session: MediaSession
    private fun routeVolume() {
        val remote = receiver
        if (remote == null) session.setPlaybackToLocal(AudioBridge.attributes)
        else session.setPlaybackToRemote(remote)
    }
    private lateinit var wake: PowerManager.WakeLock
    // On Android 14+ the former high-performance Wi-Fi lock only works with the
    // screen on. The stream's read-ahead and the CPU wake lock serve screen-off playback.
    @Suppress("DEPRECATION")
    private val wifi by lazy {
        if (Build.VERSION.SDK_INT >= 34) null else
            (applicationContext.getSystemService(WIFI_SERVICE) as? android.net.wifi.WifiManager)
                ?.createWifiLock(android.net.wifi.WifiManager.WIFI_MODE_FULL_HIGH_PERF, "Tonearm:stream")
                ?.apply { setReferenceCounted(false) }
    }

    private fun keepPlaybackAwake(active: Boolean) {
        if (active && !wake.isHeld) wake.acquire()
        if (!active && wake.isHeld) wake.release()
        wifi?.let {
            if (active && !it.isHeld) it.acquire()
            if (!active && it.isHeld) it.release()
        }
    }
    private val manager get() = getSystemService(AudioManager::class.java)
    private var focused = false
    private var foreground = false
    private val loss = AudioManager.OnAudioFocusChangeListener { change ->
        audioFocus = when (change) {
            AudioManager.AUDIOFOCUS_GAIN -> "Granted"
            AudioManager.AUDIOFOCUS_LOSS -> "Lost"
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK -> "Ducking requested"
            else -> "Interrupted"
        }
        if (castMode == null && change < 0) AudioBridge.control("pause")
    }
    private val focusRequest by lazy {
        if (Build.VERSION.SDK_INT >= 26) AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(AudioBridge.attributes).setOnAudioFocusChangeListener(loss)
            .setWillPauseWhenDucked(true).build() else null
    }
    private val noisy = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            // Claiming a USB interface removes its Android mixer port. The USB host inventory
            // reports an actual unplug separately and pauses playback before changing outputs.
            if (castMode == null && intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY &&
                !AndroidOutputs.selected.startsWith("usb-host:")) AudioBridge.control("pause")
        }
    }

    override fun onCreate() {
        super.onCreate()
        instance = this
        wake = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Tonearm:playback").apply { setReferenceCounted(false) }
        if (Build.VERSION.SDK_INT >= 26) getSystemService(NotificationManager::class.java)
            .createNotificationChannel(NotificationChannel(CHANNEL, "Playback", NotificationManager.IMPORTANCE_LOW))
        session = MediaSession(this, "Tonearm").apply {
            setSessionActivity(openApp(this@PlaybackService))
            setCallback(object : MediaSession.Callback() {
                override fun onPlay() = transport("play")
                override fun onPause() = transport("pause")
                override fun onStop() = transport("stop")
                override fun onSkipToNext() = transport("next")
                override fun onSkipToPrevious() = transport("previous")
                override fun onSeekTo(pos: Long) = AudioBridge.control("seek", pos)
                override fun onCustomAction(action: String, extras: android.os.Bundle?) {
                    if (extrasForTrack().any { it.command == action }) AudioBridge.control(action)
                }
            })
            isActive = true
        }
        routeVolume()
        ContextCompat.registerReceiver(this, noisy, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
            ContextCompat.RECEIVER_NOT_EXPORTED)
        metadata()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        starting = false
        // Even a Stop racing with startup must fulfil the foreground-service contract.
        promote()
        if (state != "stopped") intent?.action?.let { transport(it) }
        refresh()
        return START_NOT_STICKY
    }

    private fun transport(command: String) {
        if (command == "play" && state != "playing") {
            state = "loading"
            promote()
        }
        AudioBridge.control(command)
    }

    @Suppress("DEPRECATION")
    private fun takeFocus(): Boolean {
        if (!focused) {
            val result = if (Build.VERSION.SDK_INT >= 26) manager.requestAudioFocus(focusRequest!!)
                else manager.requestAudioFocus(loss, AudioManager.STREAM_MUSIC, AudioManager.AUDIOFOCUS_GAIN)
            focused = result == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
            audioFocus = if (focused) "Granted" else "Denied"
        }
        return focused
    }

    @Suppress("DEPRECATION")
    private fun releaseFocus() {
        if (!focused) return
        if (Build.VERSION.SDK_INT >= 26) manager.abandonAudioFocusRequest(focusRequest!!)
        else manager.abandonAudioFocus(loss)
        focused = false
        if (audioFocus == "Granted") audioFocus = "Released"
    }

    private fun promote() {
        startForeground(NOTIFICATION, notification())
        foreground = true
    }

    private fun updateWakeLock() {
        // Server receivers and Connect players run independently of this controller.
        val remote = castMode == "shared" || castMode == "connect"
        keepPlaybackAwake((state == "playing" || state == "loading") && (!remote || sleepTimer))
    }

    private fun extrasForTrack() = if (hasTrack && state != "stopped")
        extraActions(heart, shuffle, castMode != null) else emptyList()

    private fun refreshActions() {
        if (state == "stopped") return
        publishPosition()
        if (Build.VERSION.SDK_INT < 33) notifyPlayer()
    }

    private fun refresh() {
        publishPosition()
        when (state) {
            "playing", "loading" -> {
                if (!foreground) promote() else notifyPlayer()
                updateWakeLock()
                if (state == "playing") {
                    if (castMode != null) {
                        if (focused) releaseFocus()
                    } else if (!takeFocus()) AudioBridge.control("pause")
                }
            }
            "paused" -> {
                keepPlaybackAwake(false)
                releaseFocus()
                if (foreground) stopForeground(STOP_FOREGROUND_DETACH)
                foreground = false
                notifyPlayer()
            }
            else -> {
                keepPlaybackAwake(false)
                releaseFocus()
                stopForeground(STOP_FOREGROUND_REMOVE)
                getSystemService(NotificationManager::class.java).cancel(NOTIFICATION)
                foreground = false
                stopSelf()
            }
        }
    }

    private fun metadata() {
        session.setMetadata(MediaMetadata.Builder()
            .putString(MediaMetadata.METADATA_KEY_TITLE, title)
            .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
            .putString(MediaMetadata.METADATA_KEY_ALBUM, album)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, duration)
            .apply { bitmap?.let { putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, it) } }.build())
    }

    private fun publishPosition() {
        val mode = when (state) {
            "playing" -> PlaybackState.STATE_PLAYING
            "loading" -> PlaybackState.STATE_BUFFERING
            "paused" -> PlaybackState.STATE_PAUSED
            else -> PlaybackState.STATE_STOPPED
        }
        val builder = PlaybackState.Builder()
            .setActions(PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE or
                PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS or
                PlaybackState.ACTION_SEEK_TO or PlaybackState.ACTION_STOP)
            .setState(mode, position, if (mode == PlaybackState.STATE_PLAYING) 1f else 0f, SystemClock.elapsedRealtime())
        for (extra in extrasForTrack()) {
            builder.addCustomAction(PlaybackState.CustomAction.Builder(extra.command, extra.label, extra.icon).build())
        }
        session.setPlaybackState(builder.build())
    }

    private fun action(command: String, icon: Int, label: String): Notification.Action {
        return Notification.Action.Builder(android.graphics.drawable.Icon.createWithResource(this, icon), label, controlIntent(this, command)).build()
    }

    @Suppress("DEPRECATION")
    private fun notification(): Notification {
        val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(this, CHANNEL) else Notification.Builder(this)
        val playing = state == "playing" || state == "loading"
        return builder.setSmallIcon(android.R.drawable.ic_media_play).setContentTitle(title).setContentText(artist)
            .setSubText(if (hasTrack) signal.text else null)
            .setLargeIcon(bitmap)
            .setContentIntent(openApp(this)).setOnlyAlertOnce(true).setOngoing(playing).setShowWhen(false)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .addAction(action("previous", android.R.drawable.ic_media_previous, "Previous"))
            .addAction(if (playing) action("pause", android.R.drawable.ic_media_pause, "Pause")
                else action("play", android.R.drawable.ic_media_play, "Play"))
            .addAction(action("next", android.R.drawable.ic_media_next, "Next"))
            .apply {
                // Android 13 and later use PlaybackState custom actions for these slots.
                if (Build.VERSION.SDK_INT < 33) {
                    extrasForTrack().forEach { addAction(action(it.command, it.icon, it.label)) }
                }
            }
            .setStyle(Notification.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0, 1, 2))
            .build()
    }

    private fun notifyPlayer() = getSystemService(NotificationManager::class.java).notify(NOTIFICATION, notification())

    override fun onTaskRemoved(rootIntent: Intent?) {
        if (state == "paused") { AudioBridge.control("stop"); stopSelf() }
        super.onTaskRemoved(rootIntent)
    }

    override fun onDestroy() {
        instance = null
        keepPlaybackAwake(false)
        releaseFocus()
        unregisterReceiver(noisy)
        session.release()
        getSystemService(NotificationManager::class.java).cancel(NOTIFICATION)
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null
}
