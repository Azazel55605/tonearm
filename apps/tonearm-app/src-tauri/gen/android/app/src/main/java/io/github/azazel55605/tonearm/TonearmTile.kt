package io.github.azazel55605.tonearm

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.graphics.drawable.Icon
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService

/** Play or pause from Quick Settings; opens the app when nothing is loaded. */
class TonearmTile : TileService() {
    override fun onTileAdded() {
        setAdded(this, true)
        render()
    }
    override fun onTileRemoved() = setAdded(this, false)
    override fun onStartListening() = render()

    override fun onClick() {
        val playback = PlaybackService.widgetState()
        if (playback == null) {
            open()
            return
        }
        try {
            PlaybackService.controlIntent(this, if (playback.playing) "pause" else "play").send()
        } catch (_: android.app.PendingIntent.CanceledException) {
            open()
        }
    }

    private fun open() {
        if (Build.VERSION.SDK_INT >= 34) {
            startActivityAndCollapse(PlaybackService.openApp(this))
        } else {
            @Suppress("DEPRECATION")
            startActivityAndCollapse(Intent(this, MainActivity::class.java)
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP))
        }
    }

    private fun render() {
        val tile = qsTile ?: return
        val view = TileView.of(PlaybackService.widgetState())
        tile.label = getString(R.string.app_name)
        tile.state = if (view.active) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
        tile.icon = Icon.createWithResource(this, view.icon)
        tile.contentDescription = view.description
        if (Build.VERSION.SDK_INT >= 29) tile.subtitle = view.subtitle
        tile.updateTile()
    }

    companion object {
        private const val PREFS = "tonearm.tile"
        fun added(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean("added", false)
        fun setAdded(context: Context, value: Boolean) =
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean("added", value).apply()
        /** Asks the system to show the tile's new state. */
        fun refresh(context: Context) {
            if (!added(context)) return
            runCatching { requestListeningState(context, ComponentName(context, TonearmTile::class.java)) }
        }
    }
}
