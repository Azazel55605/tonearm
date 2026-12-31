package com.tonearm.player

import android.Manifest
import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.provider.OpenableColumns
import org.json.JSONObject
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit

/** The UI thread only launches system dialogs. JNI waits and reads on a blocking worker. */
internal object LibraryTools {
    private const val CHANNEL = "tonearm-library"
    private const val MAX_BYTES = 1_500_000
    private var document: CompletableFuture<Uri?>? = null
    private var permission: CompletableFuture<Boolean>? = null

    @Synchronized fun documentResult(code: Int, data: Intent?) {
        document?.complete(if (code == Activity.RESULT_OK) data?.data else null)
        document = null
    }
    @Synchronized fun permissionResult(granted: Boolean) {
        permission?.complete(granted)
        permission = null
    }
    fun close() {
        documentResult(Activity.RESULT_CANCELED, null)
        permissionResult(false)
    }

    private fun choose(screen: MainActivity, intent: Intent): Uri? {
        val pending = CompletableFuture<Uri?>()
        synchronized(this) {
            check(document == null) { "A file picker is already open." }
            document = pending
        }
        try {
            screen.runOnUiThread {
                runCatching { screen.choosePlaylist(intent) }.onFailure { pending.completeExceptionally(it) }
            }
            return pending.get(5, TimeUnit.MINUTES)
        } finally {
            synchronized(this) { if (document === pending) document = null }
        }
    }

    private fun allow(screen: MainActivity) {
        if (Build.VERSION.SDK_INT >= 33 &&
            screen.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            val result = CompletableFuture<Boolean>()
            synchronized(this) {
                check(permission == null) { "A permission request is already open." }
                permission = result
            }
            try {
                screen.runOnUiThread {
                    runCatching { screen.allowLibraryAlerts() }.onFailure { result.completeExceptionally(it) }
                }
                check(result.get(2, TimeUnit.MINUTES)) { "Allow notifications in Android settings." }
            } finally {
                synchronized(this) { if (permission === result) permission = null }
            }
        }
        check(manager(screen).areNotificationsEnabled()) { "Allow notifications in Android settings." }
    }

    private fun manager(context: Context): NotificationManager {
        val manager = context.getSystemService(NotificationManager::class.java)
        if (Build.VERSION.SDK_INT >= 26) {
            manager.createNotificationChannel(NotificationChannel(CHANNEL, "New music", NotificationManager.IMPORTANCE_DEFAULT))
            check(manager.getNotificationChannel(CHANNEL)?.importance != NotificationManager.IMPORTANCE_NONE) {
                "Allow New music notifications in Android settings."
            }
        }
        return manager
    }

    @Suppress("DEPRECATION")
    private fun notify(context: Context, data: JSONObject) {
        val manager = manager(context)
        check(manager.areNotificationsEnabled())
        val open = PendingIntent.getActivity(context, 0,
            Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val builder = if (Build.VERSION.SDK_INT >= 26) Notification.Builder(context, CHANNEL) else Notification.Builder(context)
        manager.notify(if (data.getBoolean("device")) 105 else 106, builder
            .setSmallIcon(android.R.drawable.ic_media_play).setContentTitle("Tonearm")
            .setContentText(data.getString("body")).setContentIntent(open).setAutoCancel(true).build())
    }

    private fun file(screen: MainActivity, data: JSONObject): JSONObject {
        val save = data.getString("type") == "save"
        val intent = Intent(if (save) Intent.ACTION_CREATE_DOCUMENT else Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE).setType(if (save) "application/octet-stream" else "*/*")
        if (save) {
            val stem = data.getString("name").filter { it.isLetterOrDigit() || it in " -_" }.take(70).ifBlank { "Playlist" }
            intent.putExtra(Intent.EXTRA_TITLE, stem + "." + data.getString("format"))
        }
        val uri = choose(screen, intent) ?: return JSONObject()
        check(uri.scheme == "content") { "Choose a document." }
        val resolver = screen.applicationContext.contentResolver
        val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        } ?: "Playlist.m3u8"
        val reply = JSONObject().put("name", name)
        if (save) {
            checkNotNull(resolver.openOutputStream(uri, "wt")).use { it.write(data.getString("text").toByteArray()) }
        } else {
            val bytes = checkNotNull(resolver.openInputStream(uri)).use { input ->
                val out = java.io.ByteArrayOutputStream()
                val buf = ByteArray(16384)
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    check(out.size() + n <= MAX_BYTES) { "Choose a playlist smaller than 1.5 MB." }
                    out.write(buf, 0, n)
                }
                out.toByteArray()
            }
            val text = runCatching { bytes.decodeToString(throwOnInvalidSequence = true) }.getOrElse {
                check(name.endsWith(".m3u", ignoreCase = true)) { "Choose a UTF-8 playlist." }
                String(bytes, charset("windows-1252"))
            }
            reply.put("text", text)
        }
        return reply
    }

    fun request(context: Context, screen: MainActivity?, raw: String): String = try {
        val data = JSONObject(raw)
        when (data.getString("type")) {
            "permission" -> { allow(checkNotNull(screen)); "{}" }
            "notification" -> { notify(context, data); "{}" }
            "open", "save" -> file(checkNotNull(screen), data).toString()
            else -> error("Unknown library request.")
        }
    } catch (e: Exception) {
        JSONObject().put("error", e.message ?: "Could not finish the library request.").toString()
    }
}
