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
import android.util.TypedValue
import java.util.concurrent.Executors
import android.view.View
import android.widget.RemoteViews
import org.json.JSONObject
import kotlin.math.max
import kotlin.math.roundToInt

/** The Signal Path verdict in words, and one status per stage kind (null: stage missing). */
internal data class WidgetSignal(val status: String, val text: String, val stages: List<String?> = List(5) { null }) {
    companion object {
        fun read(value: JSONObject?): WidgetSignal {
            val stages = value?.optJSONArray("stages")
            return WidgetSignal(
                value?.optString("status", "unknown") ?: "unknown",
                value?.optString("text", "Unknown") ?: "Unknown",
                List(5) { i -> stages?.takeUnless { it.isNull(i) }?.optString(i) },
            )
        }
    }
}

/** [art] is null until the cover has loaded, or for tracks without artwork. */
internal data class WidgetPlayback(
    val title: String, val artist: String, val album: String,
    val art: WidgetArt?, val playing: Boolean, val signal: WidgetSignal,
)

/**
 * The launcher can start this provider before the activity or playback service exists.
 * With nothing loaded every size shows the regular layout with default text, never a
 * separate "open the app" layout.
 */
class TonearmWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        val pending = goAsync()
        render(context, manager, ids, PlaybackService.widgetState()) { pending.finish() }
    }

    override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, id: Int, options: Bundle) {
        val pending = goAsync()
        render(context, manager, intArrayOf(id), PlaybackService.widgetState()) { pending.finish() }
    }

    companion object {
        private const val WIDE = 250
        internal const val TALL = 120
        private const val MAX_ART = 512
        /** Below this height the 4 × 1 layout has no room for the trace under the artist. */
        private const val WIDE_TRACE = 56
        private const val IDLE_SEED = "Tonearm"
        /** 4 × 2: from these heights (dp) the status and format in words, then a second subtitle line, fit. */
        private const val LARGE_STATUS = 148
        private const val LARGE_TWO_LINES = 164
        /** 4 × 2: padding around the content, the gap after the cover, and transport's width. */
        private const val LARGE_PADDING = 8
        private const val LARGE_GAP = 12
        private const val LARGE_TRANSPORT = 136
        // Drawing the glass takes a moment; keep it off the main looper, one update at a time.
        private val renderer = Executors.newSingleThreadExecutor()

        internal fun update(context: Context, state: WidgetPlayback?) {
            val manager = AppWidgetManager.getInstance(context)
            render(context, manager, manager.getAppWidgetIds(ComponentName(context, TonearmWidget::class.java)), state)
        }

        // One layout per widget, picked from the size the launcher reports. Android 12's size
        // map leaves the pick to the launcher, and some launchers (MIUI) keep a stale size
        // after a resize and fall back to the smallest layout.
        private fun render(context: Context, manager: AppWidgetManager, ids: IntArray, state: WidgetPlayback?, done: () -> Unit = {}) {
            if (ids.isEmpty()) return done()
            renderer.execute {
                try {
                    for (id in ids) manager.updateAppWidget(id, views(context, state, manager.getAppWidgetOptions(id)))
                } catch (e: RuntimeException) {
                    Log.w("TonearmWidget", "Could not draw the widget", e)
                } finally {
                    done()
                }
            }
        }

        /** The 4 × 2 cover's side in dp on Android 12+: the full height, leaving room for transport. */
        internal fun largeCover(width: Int, height: Int): Int =
            minOf(height - 2 * LARGE_PADDING, width - 2 * LARGE_PADDING - LARGE_GAP - LARGE_TRANSPORT).coerceAtLeast(56)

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
            return fill(context, layout(width, height), state, width, height)
        }

        // Every call sets every view: a launcher may reapply onto the views of the previous update.
        internal fun fill(context: Context, layout: Int, state: WidgetPlayback?, width: Int, height: Int): RemoteViews =
            RemoteViews(context.packageName, layout).apply {
                val open = PlaybackService.openApp(context)
                // Without artwork (or before it loads) the app's generated cover stands in.
                val art = state?.art ?: WidgetArt.generated(context, state?.let { "${it.artist} — ${it.album}" } ?: IDLE_SEED)
                WidgetLook.backdrop(this, context, layout, width, height, art)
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
                setImageViewBitmap(R.id.widget_art, art.bitmap)
                val trace = state != null && (layout != R.layout.widget_wide || height >= WIDE_TRACE)
                if (trace) {
                    WidgetLook.trace(this, context, state!!.signal.stages)
                    setContentDescription(R.id.widget_trace, context.getString(R.string.widget_signal_path, state.signal.text))
                }
                setViewVisibility(R.id.widget_trace, if (trace) View.VISIBLE else View.GONE)
                setOnClickPendingIntent(R.id.widget_art, open)
                setOnClickPendingIntent(R.id.widget_titles, open)
                if (layout != R.layout.widget_square) {
                    setViewVisibility(R.id.widget_previous, skip)
                    if (state != null) setOnClickPendingIntent(R.id.widget_previous, PlaybackService.controlIntent(context, "previous"))
                }
                if (layout == R.layout.widget_large) {
                    val detail = height >= LARGE_STATUS
                    setInt(R.id.widget_subtitle, "setMaxLines", if (height >= LARGE_TWO_LINES) 2 else 1)
                    if (Build.VERSION.SDK_INT >= 31) {
                        val side = largeCover(width, height).toFloat()
                        setViewLayoutWidth(R.id.widget_art, side, TypedValue.COMPLEX_UNIT_DIP)
                        setViewLayoutHeight(R.id.widget_art, side, TypedValue.COMPLEX_UNIT_DIP)
                    }
                    if (state == null || !detail) {
                        setViewVisibility(R.id.widget_signal, View.GONE)
                        return@apply
                    }
                    val color = when (state.signal.status) {
                        "bitPerfect" -> R.color.ta_status_bit_perfect
                        "modified" -> R.color.ta_status_modified
                        "problem" -> R.color.ta_status_problem
                        else -> R.color.ta_status_unknown
                    }
                    // The column is narrow: the status on one line, the format on the next.
                    setTextViewText(R.id.widget_signal, state.signal.text.replace(" · ", "\n"))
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
