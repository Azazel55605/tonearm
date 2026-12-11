package io.github.azazel55605.tonearm

import android.content.Context
import android.content.res.Configuration
import android.content.res.Resources
import android.graphics.Bitmap
import android.graphics.drawable.Icon
import android.os.Build
import android.widget.RemoteViews
import androidx.core.content.res.ResourcesCompat
import kotlin.math.min

/** A cover ready for the widget: the bitmap it shows, and the light and colours its glass takes. */
internal class WidgetArt(val bitmap: Bitmap, val light: GlassLight, val dominant: Int, val vibrant: Int) {
    companion object {
        private const val LIGHT = 16
        private const val PALETTE = 32
        private const val GENERATED = 256
        private val generated = lru<String, WidgetArt>(4)

        /** Off the main looper: scales the cover twice and blurs the smaller copy. */
        fun of(context: Context, image: Bitmap): WidgetArt {
            val tokens = WidgetLook.tokens(context, night = true)
            val (dominant, vibrant) = WidgetGlass.palette(pixels(image, PALETTE)) ?: (tokens.artDominant to tokens.artVibrant)
            return WidgetArt(TonearmWidget.widgetCover(context, image),
                GlassLight.of(pixels(image, LIGHT), LIGHT, tokens.ambientSaturate), dominant, vibrant)
        }

        /** The app's generated cover for [seed] ("Artist — Album"), for tracks without artwork. */
        fun generated(context: Context, seed: String): WidgetArt = synchronized(generated) {
            generated.getOrPut(seed) {
                val plinth = WidgetLook.tokens(context, night = true).plinth
                val px = WidgetGlass.generatedCover(seed, GENERATED, plinth)
                of(context, Bitmap.createBitmap(px, GENERATED, GENERATED, Bitmap.Config.ARGB_8888))
            }
        }

        private fun pixels(image: Bitmap, size: Int): IntArray {
            val small = Bitmap.createScaledBitmap(image, size, size, true)
            return IntArray(size * size).also { small.getPixels(it, 0, size, 0, 0, size, size) }
        }
    }
}

internal fun <K, V> lru(capacity: Int) = object : LinkedHashMap<K, V>(capacity, 0.75f, true) {
    override fun removeEldestEntry(eldest: MutableMap.MutableEntry<K, V>?) = size > capacity
}

/** Draws the glass and the Signal Path trace for one widget, in both themes on Android 12+. */
internal object WidgetLook {
    private val tokens = HashMap<Boolean, GlassTokens>()
    private val backdrops = lru<String, Bitmap>(8)

    fun tokens(context: Context, night: Boolean): GlassTokens = synchronized(tokens) {
        tokens.getOrPut(night) {
            val themed = themedContext(context, night)
            val res = themed.resources
            fun color(id: Int) = themed.getColor(id)
            fun number(id: Int) = ResourcesCompat.getFloat(res, id)
            GlassTokens(
                plinth = color(R.color.ta_plinth), surface = color(R.color.ta_surface),
                sheen = color(R.color.ta_glass_sheen), specular = color(R.color.ta_glass_specular),
                edge = color(R.color.ta_glass_edge), innerLight = color(R.color.ta_glass_inner_light),
                rimBright = color(R.color.ta_glass_rim_bright), rimDim = color(R.color.ta_glass_rim_dim),
                grain = color(R.color.ta_grain), shadow = color(R.color.ta_shadow_soft),
                absent = color(R.color.ta_hairline), artDominant = color(R.color.ta_art_dominant),
                artVibrant = color(R.color.ta_art_vibrant),
                artMix = number(R.dimen.ta_glass_art_mix), artDarken = number(R.dimen.ta_glass_art_darken),
                rimArtMix = number(R.dimen.ta_glass_rim_art_mix), transmission = number(R.dimen.ta_glass_transmission),
                overlayTransmission = number(R.dimen.ta_glass_overlay_transmission),
                transparency = number(R.dimen.ta_glass_transparency), grainStrength = number(R.dimen.ta_grain_strength),
                ambientOpacity = number(R.dimen.ta_ambient_opacity), ambientArtMix = number(R.dimen.ta_ambient_art_mix),
                ambientSaturate = number(R.dimen.ta_ambient_saturate), lighten = res.getBoolean(R.bool.ta_glass_lighten),
            )
        }
    }

    private val systemNight get() =
        Resources.getSystem().configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES

    /** Pixels per dp: enough for a crisp 1 dp rim without sending full-resolution bitmaps. */
    private fun scale(context: Context) = min(context.resources.displayMetrics.density, 2f)

    private fun dp(context: Context, id: Int) = context.resources.getDimension(id) / context.resources.displayMetrics.density

    /** Sets [viewId] to the light and dark images, or to the current theme's before Android 12. */
    private fun RemoteViews.setThemed(viewId: Int, draw: (night: Boolean) -> Bitmap) {
        if (Build.VERSION.SDK_INT >= 31) {
            setIcon(viewId, "setImageIcon", Icon.createWithBitmap(draw(false)), Icon.createWithBitmap(draw(true)))
        } else {
            setImageViewBitmap(viewId, draw(systemNight))
        }
    }

    fun backdrop(views: RemoteViews, context: Context, layout: Int, width: Int, height: Int, art: WidgetArt) {
        val scale = scale(context)
        val radius = dp(context, if (Build.VERSION.SDK_INT >= 31) android.R.dimen.system_app_widget_background_radius else R.dimen.ta_radius_lg)
        val inner = dp(context, if (Build.VERSION.SDK_INT >= 31) android.R.dimen.system_app_widget_inner_radius else R.dimen.ta_radius_md)
        val w = width.toFloat(); val h = height.toFloat()
        val cover = when (layout) {
            R.layout.widget_wide -> dp(context, R.dimen.widget_cover_wide).let { floatArrayOf(dp(context, R.dimen.ta_space_3), (h - it) / 2, it, inner) }
            R.layout.widget_large -> {
                val side = if (Build.VERSION.SDK_INT >= 31) TonearmWidget.largeCover(width, height).toFloat()
                    else dp(context, R.dimen.widget_cover_large)
                val pad = dp(context, R.dimen.ta_space_2)
                floatArrayOf(pad, (h - side) / 2, side, inner)
            }
            else -> null
        }
        val band = if (layout == R.layout.widget_square) dp(context, R.dimen.widget_band_height) else null
        views.setThemed(R.id.widget_backdrop) { night ->
            val key = "$layout:$width:$height:$scale:$night:${System.identityHashCode(art)}"
            synchronized(backdrops) {
                backdrops.getOrPut(key) {
                    val b = GlassBackdrop(w, h, scale, radius, art.light, art.dominant, art.vibrant, band, cover)
                    bitmap(WidgetGlass.paint(tokens(context, night), b), WidgetGlass.pixelSize(w, scale), WidgetGlass.pixelSize(h, scale))
                }
            }
        }
    }

    fun trace(views: RemoteViews, context: Context, stages: List<String?>) {
        val scale = scale(context)
        views.setThemed(R.id.widget_trace) { night ->
            val t = tokens(context, night)
            val themed = themedContext(context, night)
            val colors = stages.map { status ->
                when (status) {
                    null -> null
                    "bitPerfect" -> themed.getColor(R.color.ta_status_bit_perfect)
                    "modified" -> themed.getColor(R.color.ta_status_modified)
                    "problem" -> themed.getColor(R.color.ta_status_problem)
                    else -> themed.getColor(R.color.ta_status_unknown)
                }
            }
            bitmap(WidgetGlass.trace(t, colors, scale),
                WidgetGlass.pixelSize(WidgetGlass.TRACE_WIDTH, scale), WidgetGlass.pixelSize(WidgetGlass.TRACE_HEIGHT, scale))
        }
    }

    private fun themedContext(context: Context, night: Boolean): Context {
        val config = Configuration(context.resources.configuration).apply {
            uiMode = (uiMode and Configuration.UI_MODE_NIGHT_MASK.inv()) or
                if (night) Configuration.UI_MODE_NIGHT_YES else Configuration.UI_MODE_NIGHT_NO
        }
        return context.createConfigurationContext(config)
    }

    private fun bitmap(px: IntArray, w: Int, h: Int) = Bitmap.createBitmap(px, w, h, Bitmap.Config.ARGB_8888)
}
