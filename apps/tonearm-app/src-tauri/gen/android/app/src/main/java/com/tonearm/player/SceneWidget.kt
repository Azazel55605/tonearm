package com.tonearm.player

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.graphics.drawable.Icon
import android.os.Build
import android.view.View
import android.widget.RemoteViews
import org.json.JSONArray
import java.util.concurrent.atomic.AtomicReference

/** The launcher receives an opaque grant. Rust resolves it against the current account and mapping. */
internal object SceneShortcuts {
    private const val ACTION = "com.tonearm.player.SCENE"
    private const val EXTRA = "grant"
    private val pending = AtomicReference<String?>(null)
    private fun prefs(context: Context) = context.getSharedPreferences("scene-launchers", Context.MODE_PRIVATE)

    fun accept(intent: Intent?) {
        if (intent?.action != ACTION || intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
        val token = intent.getStringExtra(EXTRA) ?: return
        intent.removeExtra(EXTRA)
        if (!token.matches(Regex("[a-f0-9]{32}"))) return
        pending.set(token)
        AudioBridge.sceneRequested()
    }

    fun take(): String = pending.getAndSet(null).orEmpty()

    private fun launch(context: Context, token: String) = Intent(context, MainActivity::class.java)
        .setAction(ACTION).putExtra(EXTRA, token)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP)

    fun publish(context: Context, json: String) {
        val prefs = prefs(context)
        if (prefs.getString("items", "[]") != json) {
            prefs.edit().putString("items", json).apply()
            val manager = AppWidgetManager.getInstance(context)
            val ids = manager.getAppWidgetIds(ComponentName(context, SceneWidget::class.java))
            update(context, manager, ids)
        }
        if (Build.VERSION.SDK_INT < 25 || prefs.getString("published", "[]") == json) return
        val manager = context.getSystemService(ShortcutManager::class.java) ?: return
        // Some TV launchers don't implement shortcuts. The widget works independently.
        runCatching {
            val rows = JSONArray(json)
            val shortcuts = (0 until minOf(rows.length(), manager.maxShortcutCountPerActivity)).map { i ->
                val row = rows.getJSONObject(i)
                val token = row.getString("token")
                ShortcutInfo.Builder(context, "scene-$token")
                    .setShortLabel(row.getString("name"))
                    .setRank(i)
                    .setIcon(Icon.createWithResource(context, R.mipmap.ic_launcher))
                    .setIntent(launch(context, token)).build()
            }
            if (manager.setDynamicShortcuts(shortcuts)) prefs.edit().putString("published", json).apply()
        }
    }

    fun update(context: Context, manager: AppWidgetManager, ids: IntArray) {
        if (ids.isEmpty()) return
        val rows = JSONArray(prefs(context).getString("items", "[]"))
        val views = RemoteViews(context.packageName, R.layout.widget_scenes)
        val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        views.setViewVisibility(R.id.scene_empty, if (rows.length() == 0) View.VISIBLE else View.GONE)
        views.setOnClickPendingIntent(R.id.scene_empty, PendingIntent.getActivity(
            context, 0, Intent(context, MainActivity::class.java), flags))
        listOf(R.id.scene_first, R.id.scene_second, R.id.scene_third).forEachIndexed { index, id ->
            val item = rows.optJSONObject(index)
            views.setViewVisibility(id, if (item == null) View.GONE else View.VISIBLE)
            if (item != null) {
                val token = item.getString("token")
                views.setTextViewText(id, item.getString("name"))
                views.setOnClickPendingIntent(id, PendingIntent.getActivity(
                    context, token.hashCode(), launch(context, token), flags))
            }
        }
        manager.updateAppWidget(ids, views)
    }
}

class SceneWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) =
        SceneShortcuts.update(context, manager, ids)
}
