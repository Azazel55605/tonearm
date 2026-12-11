package io.github.azazel55605.tonearm

import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/*
 * The widget's smoked glass, drawn into pixels the way glass.css and the ambient light draw
 * it in the app. Plain Kotlin on ARGB ints, without android.graphics, so JVM tests can check
 * every pixel. Text contrast holds because the compositing is the same as the token build's
 * contrast check (scripts/build-tokens.ts): ambient light over the album-tinted ground,
 * attenuated by the pane, under the art-tinted glass tint at the default transparency.
 */

/** Colours and amounts from the generated tonearm_colors.xml of one theme. */
internal data class GlassTokens(
    val plinth: Int,
    /** glassSolid.thick: the thick tint over the plinth. */
    val surface: Int,
    val sheen: Int,
    val specular: Int,
    val edge: Int,
    val innerLight: Int,
    val rimBright: Int,
    val rimDim: Int,
    val grain: Int,
    val shadow: Int,
    val absent: Int,
    val artDominant: Int,
    val artVibrant: Int,
    val artMix: Float,
    val artDarken: Float,
    val rimArtMix: Float,
    val transmission: Float,
    val overlayTransmission: Float,
    val transparency: Float,
    val grainStrength: Float,
    val ambientOpacity: Float,
    val ambientArtMix: Float,
    val ambientSaturate: Float,
    val lighten: Boolean,
)

/** A cover reduced to a small, blurred, saturated square: the light behind the glass. */
internal class GlassLight(val size: Int, val pixels: IntArray) {
    /** Bilinear sample at (u, v) in 0..1, clamped at the edges. */
    fun sample(u: Float, v: Float): Int {
        val x = (u * size - 0.5f).coerceIn(0f, size - 1f)
        val y = (v * size - 0.5f).coerceIn(0f, size - 1f)
        val x0 = x.toInt(); val y0 = y.toInt()
        val x1 = min(x0 + 1, size - 1); val y1 = min(y0 + 1, size - 1)
        val fx = x - x0; val fy = y - y0
        val top = Rgb.mix(pixels[y0 * size + x0], pixels[y0 * size + x1], fx)
        val bottom = Rgb.mix(pixels[y1 * size + x0], pixels[y1 * size + x1], fx)
        return Rgb.mix(top, bottom, fy)
    }

    companion object {
        /** [pixels] is a square [size] × [size] ARGB image of the cover (about 16 px is plenty). */
        fun of(pixels: IntArray, size: Int, saturate: Float): GlassLight {
            var p = pixels.copyOf()
            val radius = max(1, size / 6)
            repeat(3) { p = boxBlur(p, size, radius) }
            return GlassLight(size, IntArray(p.size) { Rgb.saturate(p[it], saturate) })
        }

        private fun boxBlur(src: IntArray, size: Int, radius: Int): IntArray {
            fun pass(input: IntArray, horizontal: Boolean): IntArray = IntArray(input.size) { i ->
                val x = i % size; val y = i / size
                var r = 0; var g = 0; var b = 0; var n = 0
                for (d in -radius..radius) {
                    val sx = if (horizontal) (x + d).coerceIn(0, size - 1) else x
                    val sy = if (horizontal) y else (y + d).coerceIn(0, size - 1)
                    val c = input[sy * size + sx]
                    r += Rgb.r(c); g += Rgb.g(c); b += Rgb.b(c); n++
                }
                Rgb.of(255, r / n, g / n, b / n)
            }
            return pass(pass(src, true), false)
        }
    }
}

/** What to draw behind one widget. Sizes in dp; [scale] is pixels per dp. */
internal data class GlassBackdrop(
    val width: Float,
    val height: Float,
    val scale: Float,
    val radius: Float,
    val light: GlassLight?,
    val dominant: Int,
    val vibrant: Int,
    /** 2 × 2: only a band of this height at the bottom is glass, over the cover; the rest is clear. */
    val band: Float? = null,
    /** Where the cover sits, for its shadow: left, top, size, corner radius. */
    val cover: FloatArray? = null,
)

internal object WidgetGlass {
    private const val GRAIN_TILE = 128
    private const val INNER_LIGHT = 16f
    private const val SHEEN_DEPTH = 0.38f
    private const val SHADOW_DROP = 3f
    private const val SHADOW_SIGMA = 6f
    /** A share of color.shadow.soft, so the shadow reads as depth and not as a darker panel. */
    private const val SHADOW_STRENGTH = 0.55f
    private const val AMBIENT_SCALE = 1.2f

    fun pixelSize(dp: Float, scale: Float) = max(1, (dp * scale).roundToInt())

    /** The album colour the ground and the tint take on (glass.artDarken toward the plinth). */
    fun artTint(t: GlassTokens, dominant: Int) = Rgb.mix(dominant, t.plinth, t.artDarken)

    /** The pane's colour over an opaque backdrop: attenuate, tint, as in glass.css. */
    fun pane(t: GlassTokens, backdrop: Int, gain: Float, dominant: Int): Int {
        val tint = Rgb.withAlpha(Rgb.mix(t.surface, artTint(t, dominant), t.artMix), 1f - t.transparency)
        return Rgb.over(tint, attenuate(t, backdrop, gain))
    }

    /** The ambient light under the pane at (u, v) of a widget: cover light over the tinted ground. */
    fun ambient(t: GlassTokens, light: Int?, dominant: Int): Int {
        val ground = Rgb.mix(t.plinth, artTint(t, dominant), t.ambientArtMix)
        return if (light == null) ground else Rgb.over(Rgb.withAlpha(light, t.ambientOpacity), ground)
    }

    private fun attenuate(t: GlassTokens, c: Int, gain: Float): Int {
        fun ch(v: Int) = if (t.lighten) (255 - (255 - v) * gain).roundToInt() else (v * gain).roundToInt()
        return Rgb.of(255, ch(Rgb.r(c)), ch(Rgb.g(c)), ch(Rgb.b(c)))
    }

    fun paint(t: GlassTokens, b: GlassBackdrop): IntArray {
        val w = pixelSize(b.width, b.scale)
        val h = pixelSize(b.height, b.scale)
        val out = IntArray(w * h)
        val rim = Rgb.mix(t.rimBright, b.vibrant, t.rimArtMix)
        val paneTop = if (b.band == null) 0f else b.height - b.band
        val paneHeight = b.height - paneTop
        // Ambient light covers the widget like the window, scaled up; the 2 × 2 band shows the
        // cover itself, cropped like the ImageView beneath it.
        val side = max(b.width, b.height) * (if (b.band == null) AMBIENT_SCALE else 1f)
        val gain = if (b.band == null) t.transmission else t.overlayTransmission
        // CSS linear-gradient(145deg): length |w sin a| + |h cos a| along (sin a, -cos a).
        val ax = 0.5736f; val ay = 0.8192f
        val gradientLength = b.width * ax + b.height * ay
        val px = 1f / b.scale
        for (y in 0 until h) for (x in 0 until w) {
            val dx = (x + 0.5f) * px
            val dy = (y + 0.5f) * px
            val outer = coverage(roundedRect(dx, dy, 0f, 0f, b.width, b.height, b.radius), b.scale)
            if (outer <= 0f) continue
            var c = 0
            if (dy >= paneTop) {
                val u = 0.5f + (dx - b.width / 2) / side
                val v = 0.5f + (dy - b.height / 2) / side
                val sample = b.light?.sample(u, v)
                var backdrop = if (b.band == null) ambient(t, sample, b.dominant) else sample ?: t.plinth
                if (b.band == null) {
                    // Fade into the plinth at the edges so the light pools (.ta-ambient::after).
                    val d = hypot((dx / b.width - 0.5f) / 1.2f, (dy / b.height - 0.2f) / 0.9f)
                    backdrop = Rgb.mix(backdrop, t.plinth, ((d - 0.3f) / 0.55f).coerceIn(0f, 1f))
                }
                c = pane(t, backdrop, gain, b.dominant)
                val py = dy - paneTop
                c = Rgb.over(Rgb.scaleAlpha(t.sheen, (1f - py / (SHEEN_DEPTH * paneHeight)).coerceIn(0f, 1f)), c)
                // inset 0 18px 32px -20px: the blurred edge of a shadow that ends 2 dp above the
                // pane, about Φ((-2 - y) / 16) of the colour (logistic approximation).
                val inner = 1f / (1f + exp(1.702f * (2f + py) / INNER_LIGHT))
                c = Rgb.over(Rgb.scaleAlpha(t.innerLight, inner), c)
                if (py < 1f) c = Rgb.over(Rgb.scaleAlpha(t.specular, min(1f, (1f - py) * b.scale)), c)
                b.cover?.let { (left, top, size, r) ->
                    val dist = roundedRect(dx, dy, left, top + SHADOW_DROP, size, size, r)
                    if (dist > 0f) {
                        val a = SHADOW_STRENGTH * exp(-(dist * dist) / (2 * SHADOW_SIGMA * SHADOW_SIGMA))
                        c = Rgb.over(Rgb.scaleAlpha(t.shadow, a), c)
                    }
                }
            }
            if (grain(x, y)) c = Rgb.over(Rgb.scaleAlpha(t.grain, t.grainStrength), c)
            // The edge and the rim: a 1 dp ring, lit top-left by the album's vibrant colour.
            val ring = outer - coverage(roundedRect(dx, dy, 1f, 1f, b.width - 2f, b.height - 2f, max(0f, b.radius - 1f)), b.scale)
            if (ring > 0f) {
                val g = ((dx * ax + dy * ay) / gradientLength).coerceIn(0f, 1f)
                val light = when {
                    g < 0.3f -> Rgb.scaleAlpha(rim, 1f - g / 0.3f)
                    g > 0.7f -> Rgb.scaleAlpha(t.rimDim, (g - 0.7f) / 0.3f)
                    else -> 0
                }
                val edged = Rgb.over(light, Rgb.over(t.edge, c))
                c = Rgb.mix(c, edged, ring)
            }
            out[y * w + x] = Rgb.scaleAlpha(c, outer)
        }
        return out
    }

    /** About half the pixels of a fixed tile carry a speck, like the app's grain tile. */
    private fun grain(x: Int, y: Int): Boolean {
        var s = (x % GRAIN_TILE) * 73_856_093 xor (y % GRAIN_TILE) * 19_349_663 xor 0x2545f491
        s = s xor (s shl 13); s = s xor (s ushr 17); s = s xor (s shl 5)
        return s and 1 == 1
    }

    /** Signed distance (dp) from a point to a rounded rectangle; negative inside. */
    fun roundedRect(x: Float, y: Float, left: Float, top: Float, width: Float, height: Float, radius: Float): Float {
        val r = min(radius, min(width, height) / 2)
        val qx = abs(x - (left + width / 2)) - (width / 2 - r)
        val qy = abs(y - (top + height / 2)) - (height / 2 - r)
        return hypot(max(qx, 0f), max(qy, 0f)) + min(max(qx, qy), 0f) - r
    }

    private fun coverage(distance: Float, scale: Float) = (0.5f - distance * scale).coerceIn(0f, 1f)

    // ---- Signal Path trace (SignalTrace): five pills in the stage colours, glowing when present ----

    const val TRACE_WIDTH = 68f
    const val TRACE_HEIGHT = 10f
    private const val SEGMENT_GAP = 3f
    private const val SEGMENT_HEIGHT = 3f
    private const val GLOW_SIGMA = 4f
    /** The 70% of the status colour in the app's glow. */
    private const val GLOW_STRENGTH = 0.7f
    /** The halo fades to nothing over this distance (dp) from the image's edges. */
    private const val GLOW_FADE = 2.5f

    /** The standard normal CDF (logistic approximation): the share of a blur past [z] sigmas. */
    private fun phi(z: Float) = 1f / (1f + exp(-1.702f * z))

    /** [colors] holds one colour per stage kind, or null for a missing stage. */
    fun trace(t: GlassTokens, colors: List<Int?>, scale: Float): IntArray {
        val w = pixelSize(TRACE_WIDTH, scale)
        val h = pixelSize(TRACE_HEIGHT, scale)
        val segment = (TRACE_WIDTH - SEGMENT_GAP * (colors.size - 1)) / colors.size
        val top = (TRACE_HEIGHT - SEGMENT_HEIGHT) / 2
        val out = IntArray(w * h)
        // box-shadow: 0 0 8px of the pill: the pill blurred (sigma 4 dp), which for a 3 dp
        // pill is a faint halo. The image can't overflow like CSS, so the halo fades to
        // nothing before the image's edges instead of being cut off.
        fun spread(near: Float, far: Float) = phi(far / GLOW_SIGMA) - phi(near / GLOW_SIGMA)
        val fade = GLOW_FADE
        for (y in 0 until h) for (x in 0 until w) {
            val dx = (x + 0.5f) / scale
            val dy = (y + 0.5f) / scale
            val edge = min(min(dx, TRACE_WIDTH - dx), min(dy, TRACE_HEIGHT - dy)) - 0.5f / scale
            val window = (edge / fade).coerceIn(0f, 1f)
            val vertical = spread(top - dy, top + SEGMENT_HEIGHT - dy)
            var c = 0
            colors.forEachIndexed { i, color ->
                val left = i * (segment + SEGMENT_GAP)
                val d = roundedRect(dx, dy, left, top, segment, SEGMENT_HEIGHT, SEGMENT_HEIGHT / 2)
                if (color != null && d > 0f && window > 0f) {
                    val glow = GLOW_STRENGTH * spread(left - dx, left + segment - dx) * vertical * window
                    c = Rgb.over(Rgb.scaleAlpha(color, glow), c)
                }
                val fill = coverage(d, scale)
                if (fill > 0f) c = Rgb.over(Rgb.scaleAlpha(color ?: t.absent, fill), c)
            }
            out[y * w + x] = c
        }
        return out
    }

    // ---- Generated cover (Artwork.tsx generatedCover): a colour field with concentric grooves ----

    fun seedHash(seed: String): Int {
        var h = 0x811c9dc5.toInt()
        for (ch in seed) h = (h xor ch.code) * 16_777_619
        return h
    }

    /** Hue, second hue and the groove centre (in a 400 × 400 box), as generatedCover computes them. */
    fun coverParams(seed: String): FloatArray {
        // As in JavaScript: `h % 360` on the unsigned hash, `h >> n` as a signed 32-bit shift.
        val signed = seedHash(seed)
        val hue = ((signed.toLong() and 0xffffffffL) % 360).toFloat()
        return floatArrayOf(hue, (hue + 25 + (signed shr 9) % 50) % 360,
            120f + (signed shr 3) % 160, 120f + (signed shr 11) % 160)
    }

    /** A [size] × [size] cover for items without artwork, the same for a given seed as in the app. */
    fun generatedCover(seed: String, size: Int, plinth: Int): IntArray {
        val (hue, hue2, cx, cy) = coverParams(seed)
        val from = Rgb.hsl(hue, 0.42f, 0.34f)
        val to = Rgb.hsl(hue2, 0.38f, 0.14f)
        val dot = Rgb.hsl(hue2, 0.55f, 0.62f)
        val unit = 400f / size
        return IntArray(size * size) { i ->
            val x = (i % size + 0.5f) * unit
            val y = (i / size + 0.5f) * unit
            var c = Rgb.mix(from, to, ((x + y) / 800f).coerceIn(0f, 1f))
            val d = hypot(x - cx, y - cy)
            for (ring in 0 until 16) {
                val r = 30f + ring * 22f
                val half = (1 + ring % 2) / 2f
                val cover = (half + unit / 2 - abs(d - r)).coerceIn(0f, unit) / unit
                if (cover > 0f) c = Rgb.over(Rgb.of(((0.03f + (ring % 3) * 0.018f) * cover * 255).roundToInt(), 255, 255, 255), c)
            }
            c = Rgb.over(Rgb.scaleAlpha(dot, 0.85f * ((26f - d) / unit + 0.5f).coerceIn(0f, 1f)), c)
            Rgb.over(Rgb.scaleAlpha(plinth, ((3f - d) / unit + 0.5f).coerceIn(0f, 1f)), c)
        }
    }

    // ---- Palette (tonearm_core::palette), for covers that arrive without one ----

    /** Dominant and vibrant colours of RGB pixels (alpha ignored), or null without pixels. */
    fun palette(pixels: IntArray): Pair<Int, Int>? {
        if (pixels.isEmpty()) return null
        val count = IntArray(512); val sr = LongArray(512); val sg = LongArray(512); val sb = LongArray(512)
        for (p in pixels) {
            val r = Rgb.r(p); val g = Rgb.g(p); val b = Rgb.b(p)
            val key = ((r shr 5) shl 6) or ((g shr 5) shl 3) or (b shr 5)
            count[key]++; sr[key] += r.toLong(); sg[key] += g.toLong(); sb[key] += b.toLong()
        }
        fun mean(k: Int) = Rgb.of(255, (sr[k] / count[k]).toInt(), (sg[k] / count[k]).toInt(), (sb[k] / count[k]).toInt())
        var dominant = -1
        var vibrant = -1
        var best = -1L
        for (k in 0 until 512) {
            if (count[k] == 0) continue
            if (dominant < 0 || count[k] > count[dominant]) dominant = k
            val m = mean(k)
            val hi = max(Rgb.r(m), max(Rgb.g(m), Rgb.b(m)))
            val lo = min(Rgb.r(m), min(Rgb.g(m), Rgb.b(m)))
            val chroma = hi - lo
            val lightness = (hi + lo) / 2
            if (lightness in 40..215 && chroma >= 48) {
                val score = count[k].toLong() * chroma * chroma
                if (score > best) { best = score; vibrant = k }
            }
        }
        return mean(dominant) to mean(if (vibrant < 0) dominant else vibrant)
    }
}

/** ARGB colour arithmetic in sRGB, matching the token build. */
internal object Rgb {
    fun a(c: Int) = c ushr 24
    fun r(c: Int) = (c shr 16) and 255
    fun g(c: Int) = (c shr 8) and 255
    fun b(c: Int) = c and 255
    fun of(a: Int, r: Int, g: Int, b: Int) =
        (a.coerceIn(0, 255) shl 24) or (r.coerceIn(0, 255) shl 16) or (g.coerceIn(0, 255) shl 8) or b.coerceIn(0, 255)

    fun withAlpha(c: Int, alpha: Float) = of((alpha * 255).roundToInt(), r(c), g(c), b(c))
    fun scaleAlpha(c: Int, f: Float) = of((a(c) * f).roundToInt(), r(c), g(c), b(c))

    /** Linear mix toward [to] by [t], premultiplied like CSS color-mix. */
    fun mix(from: Int, to: Int, t: Float): Int {
        val fa = a(from) / 255f; val ta = a(to) / 255f
        val alpha = fa * (1 - t) + ta * t
        if (alpha <= 0f) return 0
        fun ch(f: Int, x: Int) = ((f * fa * (1 - t) + x * ta * t) / alpha).roundToInt()
        return of((alpha * 255).roundToInt(), ch(r(from), r(to)), ch(g(from), g(to)), ch(b(from), b(to)))
    }

    /** Source-over of [fg] onto [bg]; either may be translucent. */
    fun over(fg: Int, bg: Int): Int {
        val fa = a(fg) / 255f
        if (fa <= 0f) return bg
        val ba = a(bg) / 255f
        val alpha = fa + ba * (1 - fa)
        fun ch(f: Int, x: Int) = ((f * fa + x * ba * (1 - fa)) / alpha).roundToInt()
        return of((alpha * 255).roundToInt(), ch(r(fg), r(bg)), ch(g(fg), g(bg)), ch(b(fg), b(bg)))
    }

    /** CSS saturate() (the feColorMatrix saturate matrix). */
    fun saturate(c: Int, s: Float): Int {
        val r = r(c).toFloat(); val g = g(c).toFloat(); val b = b(c).toFloat()
        return of(a(c),
            ((0.213f + 0.787f * s) * r + (0.715f - 0.715f * s) * g + (0.072f - 0.072f * s) * b).roundToInt(),
            ((0.213f - 0.213f * s) * r + (0.715f + 0.285f * s) * g + (0.072f - 0.072f * s) * b).roundToInt(),
            ((0.213f - 0.213f * s) * r + (0.715f - 0.715f * s) * g + (0.072f + 0.928f * s) * b).roundToInt())
    }

    fun hsl(hue: Float, s: Float, l: Float): Int {
        val c = (1 - abs(2 * l - 1)) * s
        val hp = ((hue % 360f) + 360f) % 360f / 60f
        val x = c * (1 - abs(hp % 2 - 1))
        val (r, g, b) = when (hp.toInt()) {
            0 -> Triple(c, x, 0f); 1 -> Triple(x, c, 0f); 2 -> Triple(0f, c, x)
            3 -> Triple(0f, x, c); 4 -> Triple(x, 0f, c); else -> Triple(c, 0f, x)
        }
        val m = l - c / 2
        return of(255, ((r + m) * 255).roundToInt(), ((g + m) * 255).roundToInt(), ((b + m) * 255).roundToInt())
    }

    /** WCAG relative luminance and contrast ratio. */
    fun luminance(c: Int): Double {
        fun lin(v: Int): Double { val s = v / 255.0; return if (s <= 0.04045) s / 12.92 else Math.pow((s + 0.055) / 1.055, 2.4) }
        return 0.2126 * lin(r(c)) + 0.7152 * lin(g(c)) + 0.0722 * lin(b(c))
    }

    fun contrast(a: Int, b: Int): Double {
        val la = luminance(a); val lb = luminance(b)
        return (max(la, lb) + 0.05) / (min(la, lb) + 0.05)
    }
}
