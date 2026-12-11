package io.github.azazel55605.tonearm

import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Shader
import android.os.Build
import android.os.Bundle
import android.util.Log
import android.view.View
import android.widget.RemoteViews
import org.json.JSONObject
import kotlin.math.max
import kotlin.math.roundToInt

internal data class WidgetSignal(val status: String, val text: String) {
    companion object {
        fun read(value: JSONObject?) = WidgetSignal(
            value?.optString("status", "unknown") ?: "unknown",
            value?.optString("text", "Unknown") ?: "Unknown",
        )
    }
}

internal data class WidgetPlayback(
    val title: String, val artist: String, val album: String,
    val cover: Bitmap?, val playing: Boolean, val signal: WidgetSignal,
)

/**
 * The launcher can start this provider before the activity or playback service exists.
 * With nothing loaded every size shows the regular layout with default text, never a
 * separate "open the app" layout.
 */
class TonearmWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        render(context, manager, ids, PlaybackService.widgetState())
    }

    override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, id: Int, options: Bundle) {
        manager.updateAppWidget(id, views(context, PlaybackService.widgetState(), options))
    }

    companion object {
        private const val WIDE = 250
        internal const val TALL = 120
        private const val MAX_ART = 512

        internal fun update(context: Context, state: WidgetPlayback?) {
            val manager = AppWidgetManager.getInstance(context)
            render(context, manager, manager.getAppWidgetIds(ComponentName(context, TonearmWidget::class.java)), state)
        }

        // One layout per widget, picked from the size the launcher reports. Android 12's size
        // map leaves the pick to the launcher, and some launchers (MIUI) keep a stale size
        // after a resize and fall back to the smallest layout.
        private fun render(context: Context, manager: AppWidgetManager, ids: IntArray, state: WidgetPlayback?) {
            for (id in ids) manager.updateAppWidget(id, views(context, state, manager.getAppWidgetOptions(id)))
        }

        internal fun layout(width: Int, height: Int): Int = when {
            height >= TALL -> if (width >= WIDE) R.layout.widget_large else R.layout.widget_square
            width >= WIDE -> R.layout.widget_wide
            else -> R.layout.widget_small
        }

        /** The smaller size of the two orientations, so a layout is never clipped. */
        internal fun views(context: Context, state: WidgetPlayback?, options: Bundle): RemoteViews {
            val width = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH).takeIf { it > 0 } ?: WIDE
            val height = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT).takeIf { it > 0 } ?: 40
            Log.d("TonearmWidget", "size ${width}x$height dp (max ${options.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH)}x" +
                "${options.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT)})")
            return fill(context, layout(width, height), state)
        }

        // Every call sets every view: a launcher may reapply onto the views of the previous update.
        internal fun fill(context: Context, layout: Int, state: WidgetPlayback?): RemoteViews =
            RemoteViews(context.packageName, layout).apply {
                val open = PlaybackService.openApp(context)
                val playing = state?.playing == true
                val skip = if (state == null) View.GONE else View.VISIBLE
                setImageViewResource(R.id.widget_play, if (playing) R.drawable.ic_widget_pause else R.drawable.ic_widget_play)
                setContentDescription(R.id.widget_play, context.getString(when {
                    state == null -> R.string.widget_open
                    playing -> R.string.widget_pause
                    else -> R.string.widget_play
                }))
                setOnClickPendingIntent(R.id.widget_play,
                    if (state == null) open else PlaybackService.controlIntent(context, if (playing) "pause" else "play"))
                if (layout != R.layout.widget_square) {
                    setViewVisibility(R.id.widget_next, skip)
                    if (state != null) setOnClickPendingIntent(R.id.widget_next, PlaybackService.controlIntent(context, "next"))
                }
                if (layout == R.layout.widget_small) return@apply
                setTextViewText(R.id.widget_title, state?.title ?: context.getString(R.string.widget_nothing_playing))
                val subtitle = when {
                    state == null -> context.getString(R.string.app_name)
                    layout == R.layout.widget_large -> listOf(state.artist, state.album).filter { it.isNotBlank() }.joinToString(" · ")
                    else -> state.artist
                }
                setTextViewText(R.id.widget_subtitle, subtitle)
                if (state?.cover == null) setImageViewResource(R.id.widget_art, 0)
                else setImageViewBitmap(R.id.widget_art, state.cover)
                setOnClickPendingIntent(R.id.widget_art, open)
                setOnClickPendingIntent(R.id.widget_titles, open)
                if (layout != R.layout.widget_square) {
                    setViewVisibility(R.id.widget_previous, skip)
                    if (state != null) setOnClickPendingIntent(R.id.widget_previous, PlaybackService.controlIntent(context, "previous"))
                }
                if (layout == R.layout.widget_large) {
                    if (state == null) {
                        setViewVisibility(R.id.widget_signal, View.GONE)
                        return@apply
                    }
                    val (dot, color) = when (state.signal.status) {
                        "bitPerfect" -> R.drawable.widget_dot_bit_perfect to R.color.ta_status_bit_perfect
                        "modified" -> R.drawable.widget_dot_modified to R.color.ta_status_modified
                        "problem" -> R.drawable.widget_dot_problem to R.color.ta_status_problem
                        else -> R.drawable.widget_dot_unknown to R.color.ta_status_unknown
                    }
                    setTextViewText(R.id.widget_signal, state.signal.text)
                    setTextViewCompoundDrawablesRelative(R.id.widget_signal, dot, 0, 0, 0)
                    if (Build.VERSION.SDK_INT >= 31) setColor(R.id.widget_signal, "setTextColor", color)
                    else setTextColor(R.id.widget_signal, context.getColor(color))
                    setViewVisibility(R.id.widget_signal, View.VISIBLE)
                }
            }

        /** Decode away from the main looper. Bound both the decode and the launcher parcel. */
        internal fun artwork(bytes: ByteArray): Bitmap? {
            val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
            val longest = max(options.outWidth, options.outHeight)
            if (longest <= 0) return null
            options.inSampleSize = max(1, Integer.highestOneBit(longest / MAX_ART))
            options.inJustDecodeBounds = false
            val image = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options) ?: return null
            val scale = MAX_ART.toDouble() / max(image.width, image.height)
            return if (scale >= 1) image else Bitmap.createScaledBitmap(image,
                max(1, (image.width * scale).roundToInt()), max(1, (image.height * scale).roundToInt()), true)
        }

        internal fun widgetCover(context: Context, image: Bitmap): Bitmap {
            if (Build.VERSION.SDK_INT >= 31) return image
            val rounded = Bitmap.createBitmap(image.width, image.height, Bitmap.Config.ARGB_8888)
            val radius = context.resources.getDimension(R.dimen.ta_radius_md)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG).apply {
                shader = BitmapShader(image, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP)
            }
            Canvas(rounded).drawRoundRect(0f, 0f, image.width.toFloat(), image.height.toFloat(), radius, radius, paint)
            return rounded
        }
    }
}
