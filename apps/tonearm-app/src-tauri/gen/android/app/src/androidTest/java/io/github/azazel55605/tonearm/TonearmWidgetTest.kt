package io.github.azazel55605.tonearm

import android.Manifest
import android.appwidget.AppWidgetHost
import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.graphics.Bitmap
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.TextView
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.filters.SdkSuppress
import androidx.test.platform.app.InstrumentationRegistry
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import kotlin.math.roundToInt

@RunWith(AndroidJUnit4::class)
class TonearmWidgetTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext

    private fun size(view: View, width: Int, height: Int) {
        val density = context.resources.displayMetrics.density
        val w = (width * density).roundToInt()
        val h = (height * density).roundToInt()
        view.measure(View.MeasureSpec.makeMeasureSpec(w, View.MeasureSpec.EXACTLY),
            View.MeasureSpec.makeMeasureSpec(h, View.MeasureSpec.EXACTLY))
        view.layout(0, 0, w, h)
    }

    private fun checkControl(parent: ViewGroup, id: Int) {
        val control = parent.findViewById<View>(id) ?: return
        val bounds = Rect(0, 0, control.width, control.height)
        parent.offsetDescendantRectToMyCoords(control, bounds)
        assertTrue("Clipped control ${context.resources.getResourceEntryName(id)} at $bounds",
            !bounds.isEmpty && Rect(0, 0, parent.width, parent.height).contains(bounds))
        assertTrue(control.hasOnClickListeners())
    }

    private fun visible(parent: View, id: Int) = parent.findViewById<View>(id)?.visibility == View.VISIBLE

    @Test fun launcherCanInflateAndReapplyEverySize() {
        instrumentation.runOnMainSync {
            val parent = FrameLayout(context)
            val art = Bitmap.createBitmap(20, 20, Bitmap.Config.ARGB_8888)
            val playing = WidgetPlayback("Song", "Artist", "Album", WidgetArt.of(context, art), true,
                WidgetSignal("modified", "Modified · 96 kHz / 24-bit", listOf("bitPerfect", "bitPerfect", null, "modified", "unknown")))
            val tall = TonearmWidget.TALL
            val layouts = listOf(Triple(110, 40, R.layout.widget_small), Triple(250, 40, R.layout.widget_wide),
                Triple(110, tall, R.layout.widget_square), Triple(250, tall, R.layout.widget_large))
            for ((width, height, layout) in layouts) {
                assertEquals(layout, TonearmWidget.layout(width, height))
                val view = TonearmWidget.fill(context, layout, playing, width, height).apply(context, parent) as ViewGroup
                size(view, width, height)
                for (id in listOf(R.id.widget_previous, R.id.widget_play, R.id.widget_next)) checkControl(view, id)
                assertEquals("Pause", view.findViewById<View>(R.id.widget_play).contentDescription)
                assertNotNull("glass", view.findViewById<ImageView>(R.id.widget_backdrop).drawable)
                // The trace needs a row of its own; the 4 × 1 layout at 40 dp has none.
                assertEquals(layout == R.layout.widget_large || layout == R.layout.widget_square, visible(view, R.id.widget_trace))
                if (layout != R.layout.widget_small) {
                    assertEquals("Song", view.findViewById<TextView>(R.id.widget_title).text.toString())
                    assertTrue(view.findViewById<ImageView>(R.id.widget_art).hasOnClickListeners())
                }
                if (layout == R.layout.widget_large) {
                    assertEquals("Artist · Album", view.findViewById<TextView>(R.id.widget_subtitle).text.toString())
                    // At the minimum height the status in words gives way to transport.
                    assertFalse(visible(view, R.id.widget_signal))
                    val cover = view.findViewById<View>(R.id.widget_art)
                    assertEquals("The cover stays square", cover.width, cover.height)
                }
                TonearmWidget.fill(context, layout, playing.copy(playing = false, art = null), width, height).reapply(context, view)
                assertEquals("Play", view.findViewById<View>(R.id.widget_play).contentDescription)
                // Without artwork the generated cover stands in, as in the app.
                if (layout != R.layout.widget_small) assertNotNull(view.findViewById<ImageView>(R.id.widget_art).drawable)

                // Nothing loaded: the same layout with default text, play opens the app, no skipping.
                TonearmWidget.fill(context, layout, null, width, height).reapply(context, view)
                size(view, width, height)
                checkControl(view, R.id.widget_play)
                assertEquals("Open Tonearm", view.findViewById<View>(R.id.widget_play).contentDescription)
                assertFalse(visible(view, R.id.widget_previous))
                assertFalse(visible(view, R.id.widget_next))
                assertFalse(visible(view, R.id.widget_signal))
                assertFalse(visible(view, R.id.widget_trace))
                if (layout != R.layout.widget_small) assertNotNull(view.findViewById<ImageView>(R.id.widget_art).drawable)
                if (layout != R.layout.widget_small) {
                    assertEquals("Nothing playing", view.findViewById<TextView>(R.id.widget_title).text.toString())
                    assertEquals("Tonearm", view.findViewById<TextView>(R.id.widget_subtitle).text.toString())
                }

                // And back: skipping returns once a track is loaded again.
                TonearmWidget.fill(context, layout, playing, width, height).reapply(context, view)
                size(view, width, height)
                for (id in listOf(R.id.widget_previous, R.id.widget_play, R.id.widget_next)) checkControl(view, id)
            }
            // A usual 4 × 2 widget: the cover fills the height, the status shows in words.
            val large = TonearmWidget.fill(context, R.layout.widget_large, playing, 348, 176).apply(context, parent) as ViewGroup
            size(large, 348, 176)
            for (id in listOf(R.id.widget_previous, R.id.widget_play, R.id.widget_next)) checkControl(large, id)
            assertTrue(visible(large, R.id.widget_signal))
            assertEquals("Modified\n96 kHz / 24-bit", large.findViewById<TextView>(R.id.widget_signal).text.toString())
            val cover = large.findViewById<View>(R.id.widget_art)
            assertEquals(cover.width, cover.height)
            if (Build.VERSION.SDK_INT >= 31) {
                assertEquals(TonearmWidget.largeCover(348, 176) * context.resources.displayMetrics.density, cover.height.toFloat(), 1.5f)
            }

            // Just under two subtitle lines' height, the status still shows and transport still fits.
            val shorter = TonearmWidget.fill(context, R.layout.widget_large, playing, 348, 150).apply(context, parent) as ViewGroup
            size(shorter, 348, 150)
            for (id in listOf(R.id.widget_previous, R.id.widget_play, R.id.widget_next)) checkControl(shorter, id)
            assertTrue(visible(shorter, R.id.widget_signal))

            // A 4 × 1 widget of a usual height shows the trace under the artist.
            val tallWide = TonearmWidget.fill(context, R.layout.widget_wide, playing, 250, 72).apply(context, parent) as ViewGroup
            size(tallWide, 250, 72)
            assertTrue(visible(tallWide, R.id.widget_trace))
            assertEquals("Signal path: Modified · 96 kHz / 24-bit", tallWide.findViewById<View>(R.id.widget_trace).contentDescription)
            val wide = Bundle().apply {
                putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 150)
                putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, 170)
            }
            assertEquals(R.layout.widget_square, TonearmWidget.views(context, playing, wide).layoutId)
            assertEquals(R.layout.widget_wide, TonearmWidget.views(context, null, Bundle.EMPTY).layoutId)
        }
    }

    private fun awaitState(predicate: () -> Boolean) {
        val until = SystemClock.elapsedRealtime() + 8_000
        while (SystemClock.elapsedRealtime() < until) {
            var ready = false
            instrumentation.runOnMainSync { ready = predicate() }
            if (ready) return
            SystemClock.sleep(40)
        }
        fail("The widget host did not receive the expected playback state")
    }

    @Test @SdkSuppress(minSdkVersion = 29)
    fun systemWidgetHostFollowsTheMediaService() {
        val manager = AppWidgetManager.getInstance(context)
        val provider = ComponentName(context, TonearmWidget::class.java)
        val host = AppWidgetHost(context, 5319)
        val id = host.allocateAppWidgetId()
        try {
            instrumentation.uiAutomation.adoptShellPermissionIdentity(Manifest.permission.BIND_APPWIDGET)
            try {
                assertTrue(manager.bindAppWidgetIdIfAllowed(id, provider))
            } finally {
                instrumentation.uiAutomation.dropShellPermissionIdentity()
            }
            lateinit var view: View
            instrumentation.runOnMainSync {
                host.startListening()
                view = host.createView(context, id, manager.getAppWidgetInfo(id))
                size(view, 360, 170)
            }
            fun idle() = view.findViewById<View>(R.id.widget_play)?.contentDescription == "Open Tonearm"
            awaitState { idle() }
            fun event(json: String) = PlaybackService.update(context, JSONObject(json))
            event("""{"type":"track","title":"Test song","artist":"Artist","album":"Album"}""")
            event("""{"type":"state","state":"playing","castMode":"shared"}""")
            awaitState { view.findViewById<View>(R.id.widget_play)?.contentDescription == "Pause" }
            event("""{"type":"signal","signal":{"status":"modified","text":"Modified · 48 kHz / 16-bit"}}""")
            event("""{"type":"state","state":"paused","castMode":"shared"}""")
            awaitState { view.findViewById<View>(R.id.widget_play)?.contentDescription == "Play" &&
                PlaybackService.widgetState()?.signal?.status == "modified" }
            event("""{"type":"state","state":"stopped"}""")
            awaitState { idle() && view.findViewById<View>(R.id.widget_next)?.visibility == View.GONE }
        } finally {
            PlaybackService.update(context, JSONObject("""{"type":"state","state":"stopped"}"""))
            instrumentation.runOnMainSync { host.stopListening() }
            host.deleteHost()
        }
    }
}
