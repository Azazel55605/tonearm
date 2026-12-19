package com.tonearm.player

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.media.MediaDescription
import android.media.browse.MediaBrowser.MediaItem
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.Process
import android.service.media.MediaBrowserService
import org.json.JSONObject
import java.util.concurrent.Executors

/** The exported browser only accepts media hosts. Widget commands and playback
 * stay on the private PlaybackService, even when a client starts this service. */
internal object CarAccess {
    private const val GMS = "com.google.android.gms"
    private val hosts = setOf("com.google.android.projection.gearhead", GMS,
        "com.google.android.googlequicksearchbox", "com.android.systemui", "android")

    fun allowed(context: Context, uid: Int, name: String?): Boolean {
        if (uid == Process.myUid() || uid == Process.SYSTEM_UID) return true
        val pm = context.packageManager
        if (name == null || name !in hosts || pm.getPackagesForUid(uid)?.contains(name) != true) return false
        return try {
            val system = pm.getApplicationInfo(name, 0).flags and ApplicationInfo.FLAG_SYSTEM != 0
            system || (pm.getApplicationInfo(GMS, 0).flags and ApplicationInfo.FLAG_SYSTEM != 0 &&
                pm.checkSignatures(name, GMS) == PackageManager.SIGNATURE_MATCH)
        } catch (_: PackageManager.NameNotFoundException) {
            false
        }
    }
}

internal fun Context.carRequest(operation: String, data: String, ticket: Long = 0): JSONObject =
    JSONObject(AudioBridge.carRequest(applicationContext.dataDir.absolutePath, operation, data, ticket))

class CarBrowserService : MediaBrowserService() {
    companion object {
        private var browser: CarBrowserService? = null
        private val workers = Executors.newFixedThreadPool(3)

        // All session callbacks, browser callbacks and notifications run on main.
        internal fun changed() {
            browser?.apply {
                notifyChildrenChanged("home")
                notifyChildrenChanged("recent")
            }
        }
    }

    private val main = Handler(Looper.getMainLooper())
    private var bound = false
    private var closed = false
    private val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName, binder: IBinder) {
            if (closed) return
            // The framework holds pending browser connections until this token is ready.
            setSessionToken((binder as PlaybackService.SessionBinder).token)
            browser = this@CarBrowserService
            workers.execute { runCatching { carRequest("hearts", "") } }
        }
        override fun onServiceDisconnected(name: ComponentName) = Unit
    }

    override fun onGetRoot(clientPackageName: String, clientUid: Int, rootHints: Bundle?): BrowserRoot? {
        if (!CarAccess.allowed(this, clientUid, clientPackageName)) return null
        if (!bound) {
            bound = bindService(Intent(this, PlaybackService::class.java), connection, Context.BIND_AUTO_CREATE)
            if (!bound) return null
        }
        val root = when {
            rootHints?.getBoolean(BrowserRoot.EXTRA_RECENT) == true -> "recent"
            rootHints?.getBoolean(BrowserRoot.EXTRA_OFFLINE) == true -> "offline"
            rootHints?.getBoolean(BrowserRoot.EXTRA_SUGGESTED) == true -> "home"
            else -> "root"
        }
        return BrowserRoot(root, null)
    }

    override fun onLoadChildren(parentId: String, result: Result<MutableList<MediaItem>>) {
        result.detach()
        workers.execute {
            val items = runCatching {
                val response = carRequest("browse", parentId)
                val data = response.getJSONArray("items")
                val account = response.getString("account")
                MutableList(data.length()) { i -> item(data.getJSONObject(i), account) }
            }.getOrNull()
            main.post { if (!closed) result.sendResult(items) }
        }
    }

    private fun item(row: JSONObject, account: String): MediaItem {
        val id = row.getString("id")
        val icon = when (id) {
            "home" -> R.drawable.ic_car_home
            "library" -> R.drawable.ic_car_library
            "offline" -> R.drawable.ic_car_offline
            "streaming" -> R.drawable.ic_car_radio
            else -> null
        }
        val uri = when {
            icon != null -> Uri.parse("android.resource://$packageName/$icon")
            !row.isNull("art") -> CarArtworkProvider.uri(this, account, row.getLong("art"))
            else -> null
        }
        val description = MediaDescription.Builder().setMediaId(id)
            .setTitle(row.getString("title")).setSubtitle(row.optString("subtitle"))
            .setIconUri(uri).build()
        return MediaItem(description, if (row.getBoolean("playable")) MediaItem.FLAG_PLAYABLE else MediaItem.FLAG_BROWSABLE)
    }

    override fun onDestroy() {
        closed = true
        if (browser === this) browser = null
        if (bound) unbindService(connection)
        super.onDestroy()
    }
}
