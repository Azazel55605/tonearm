package io.github.azazel55605.tonearm

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

internal fun repoRoot(): File = generateSequence(File(System.getProperty("user.dir")!!).absoluteFile) { it.parentFile }
    .first { File(it, "fixtures/palette.example.json").exists() }

/** The generated colour resources of one theme, parsed without Android. */
internal class Theme(file: File) {
    val values: Map<String, String> = Regex("""<(?:color|item|bool) name="(\w+)"[^>]*>([^<]+)<""")
        .findAll(file.readText()).associate { it.groupValues[1] to it.groupValues[2] }

    fun color(name: String) = java.lang.Long.parseLong(values.getValue(name).removePrefix("#"), 16).toInt()
    fun number(name: String) = values.getValue(name).toFloat()

    val tokens = GlassTokens(
        plinth = color("ta_plinth"), surface = color("ta_surface"), sheen = color("ta_glass_sheen"),
        specular = color("ta_glass_specular"), edge = color("ta_glass_edge"),
        innerLight = color("ta_glass_inner_light"), rimBright = color("ta_glass_rim_bright"),
        rimDim = color("ta_glass_rim_dim"), grain = color("ta_grain"), shadow = color("ta_shadow_soft"),
        absent = color("ta_hairline"), artDominant = color("ta_art_dominant"), artVibrant = color("ta_art_vibrant"),
        artMix = number("ta_glass_art_mix"), artDarken = number("ta_glass_art_darken"),
        rimArtMix = number("ta_glass_rim_art_mix"), transmission = number("ta_glass_transmission"),
        overlayTransmission = number("ta_glass_overlay_transmission"),
        transparency = number("ta_glass_transparency"), grainStrength = number("ta_grain_strength"),
        ambientOpacity = number("ta_ambient_opacity"), ambientArtMix = number("ta_ambient_art_mix"),
        ambientSaturate = number("ta_ambient_saturate"), lighten = values.getValue("ta_glass_lighten") == "true",
    )

    companion object {
        private val res = File(repoRoot(), "apps/tonearm-app/src-tauri/gen/android/app/src/main/res")
        val light by lazy { Theme(File(res, "values/tonearm_colors.xml")) }
        val dark by lazy { Theme(File(res, "values-night/tonearm_colors.xml")) }
    }
}

class WidgetGlassTest {
    private val repo = repoRoot()
    private val themes = mapOf("light" to Theme.light, "dark" to Theme.dark)

    private val white = Rgb.of(255, 255, 255, 255)
    private val black = Rgb.of(255, 0, 0, 0)
    private val red = Rgb.of(255, 230, 20, 30)

    private fun light(theme: Theme, vararg colors: Int): GlassLight {
        val size = 16
        // Stripes of the given colours, so blurring mixes them like real artwork.
        return GlassLight.of(IntArray(size * size) { colors[(it % size) * colors.size / size] }, size, theme.tokens.ambientSaturate)
    }

    @Test fun paletteMatchesTheSharedFixture() {
        val text = File(repo, "fixtures/palette.example.json").readText()
        val pixels = Regex("""\[(\d+),\s*(\d+),\s*(\d+)]""").findAll(text.substringBefore("\"expected\""))
            .map { m -> Rgb.of(255, m.groupValues[1].toInt(), m.groupValues[2].toInt(), m.groupValues[3].toInt()) }
            .toList().toIntArray()
        val expected = Regex(""""(dominant|vibrant)":\s*"#([0-9a-f]{6})"""").findAll(text.substringAfter("\"expected\""))
            .associate { it.groupValues[1] to (0xff000000.toInt() or it.groupValues[2].toInt(16)) }
        val (dominant, vibrant) = WidgetGlass.palette(pixels)!!
        assertEquals(expected["dominant"], dominant)
        assertEquals(expected["vibrant"], vibrant)
    }

    @Test fun generatedCoverMatchesTheAppFormula() {
        // Values computed with Artwork.tsx's hash and formulas.
        assertArrayEquals(floatArrayOf(137f, 133f, 80f, -3f), WidgetGlass.coverParams("Tonearm"), 0f)
        assertArrayEquals(floatArrayOf(336f, 37f, 222f, 124f),
            WidgetGlass.coverParams("Fraw, Dual Damage — Digital Domination"), 0f)
        val plinth = themes.getValue("dark").tokens.plinth
        val cover = WidgetGlass.generatedCover("Tonearm", 64, plinth)
        assertArrayEquals(cover, WidgetGlass.generatedCover("Tonearm", 64, plinth))
        // Top-left is the first gradient stop, hsl(137 42% 34%), give or take a groove.
        val corner = cover[0]
        val stop = Rgb.hsl(137f, 0.42f, 0.34f)
        assertTrue(Rgb.contrast(corner, stop) < 1.15)
        assertNotEquals(cover[0], cover[cover.size - 1])
    }

    /** Every glass pixel a text line can sit on keeps the AA contrast the token build proves. */
    @Test fun textStaysReadableOnTheGlassWhateverTheCover() {
        for ((name, theme) in themes) {
            val text = listOf("ta_text_primary", "ta_text_secondary", "ta_status_bit_perfect",
                "ta_status_modified", "ta_status_problem", "ta_status_unknown").associateWith { theme.color(it) }
            val lights = listOf(null, light(theme, white), light(theme, black), light(theme, red, white, black))
            for (lit in lights) for (dominant in listOf(white, black, red)) for (band in listOf(null, 64f)) {
                val b = GlassBackdrop(width = 250f, height = 120f, scale = 1f, radius = 24f,
                    light = lit ?: if (band != null) light(theme, white) else null,
                    dominant = dominant, vibrant = red, band = band)
                val pixels = WidgetGlass.paint(theme.tokens, b)
                val top = if (band == null) 0 else 120 - band.toInt()
                // Inside the 1 dp rim and the corner curves, where the layouts put text.
                for (y in top + 8 until 112) for (x in 12 until 238) {
                    val p = pixels[y * 250 + x]
                    assertEquals("opaque pane at $x,$y", 255, Rgb.a(p))
                    for ((label, color) in text) {
                        val ratio = Rgb.contrast(color, p)
                        assertTrue("$name: $label on ${Integer.toHexString(p)} at $x,$y is $ratio", ratio >= 4.5)
                    }
                }
            }
        }
    }

    @Test fun clearAboveTheBandAndRoundedCorners() {
        val theme = themes.getValue("dark")
        val b = GlassBackdrop(150f, 170f, 2f, 24f, light(theme, red), red, red, band = 64f)
        val pixels = WidgetGlass.paint(theme.tokens, b)
        val w = WidgetGlass.pixelSize(150f, 2f)
        assertEquals(0, Rgb.a(pixels[0]))
        assertTrue("cover shows through above the band", Rgb.a(pixels[60 * w + 150]) < 40)
        assertEquals(255, Rgb.a(pixels[(2 * 150) * w + 150]))
    }

    /** The glow fades out inside the image: no visible box edge, and only a soft halo. */
    @Test fun traceGlowHasNoEdges() {
        val theme = themes.getValue("dark")
        val all = List<Int?>(5) { theme.color("ta_status_modified") }
        val scale = 3f
        val pixels = WidgetGlass.trace(theme.tokens, all, scale)
        val w = WidgetGlass.pixelSize(WidgetGlass.TRACE_WIDTH, scale)
        val h = WidgetGlass.pixelSize(WidgetGlass.TRACE_HEIGHT, scale)
        for (x in 0 until w) {
            assertEquals("top edge at $x", 0, Rgb.a(pixels[x]))
            assertEquals("bottom edge at $x", 0, Rgb.a(pixels[(h - 1) * w + x]))
        }
        // The pills themselves reach the sides, as in the app; the halo beside them doesn't.
        val pill = ((WidgetGlass.TRACE_HEIGHT - 3f) / 2 * scale).toInt() - 1..((WidgetGlass.TRACE_HEIGHT + 3f) / 2 * scale).toInt()
        for (y in 0 until h) {
            if (y in pill) continue
            assertEquals("left edge at $y", 0, Rgb.a(pixels[y * w]))
            assertEquals("right edge at $y", 0, Rgb.a(pixels[y * w + w - 1]))
        }
        // Just above a segment the halo of a 3 dp pill blurred by 4 dp is faint, as in the app.
        val segmentTop = ((WidgetGlass.TRACE_HEIGHT - 3f) / 2 * scale).toInt()
        assertTrue(Rgb.a(pixels[(segmentTop - 2) * w + w / 2]) < 70)
    }

    @Test fun traceGlowsOnlyForPresentStages() {
        val theme = themes.getValue("dark")
        val green = theme.color("ta_status_bit_perfect")
        val scale = 2f
        val pixels = WidgetGlass.trace(theme.tokens, listOf(green, null, null, null, green), scale)
        val w = WidgetGlass.pixelSize(WidgetGlass.TRACE_WIDTH, scale)
        val mid = WidgetGlass.pixelSize(WidgetGlass.TRACE_HEIGHT, scale) / 2
        val segment = (WidgetGlass.TRACE_WIDTH - 12f) / 5
        fun at(dp: Float) = pixels[mid * w + (dp * scale).toInt()]
        assertEquals(green or 0xff000000.toInt(), at(segment / 2))
        assertEquals(theme.tokens.absent, at(segment * 2.5f + 6f))
        // Above a present segment the glow shows; above a missing one it doesn't.
        assertTrue(Rgb.a(pixels[w + (segment / 2 * scale).toInt()]) > 0)
        assertEquals(0, Rgb.a(pixels[(segment * 2.5f + 6f).let { w + (it * scale).toInt() }]))
    }
}
