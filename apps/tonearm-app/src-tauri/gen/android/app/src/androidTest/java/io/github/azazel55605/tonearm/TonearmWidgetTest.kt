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

    @Test fun launcherCanInflateAndReapplyEverySize() {
        instrumentation.runOnMainSync {
            val parent = FrameLayout(context)
            val art = Bitmap.createBitmap(20, 20, Bitmap.Config.ARGB_8888)
            val playing = WidgetPlayback("Song", "Artist", "Album", art, true,
                WidgetSignal("modified", "Modified · 96 kHz / 24-bit"))
            val layouts = listOf(Triple(110, 40, R.layout.widget_small), Triple(250, 40, R.layout.widget_wide),
                Triple(110, 110, R.layout.widget_square), Triple(250, 110, R.layout.widget_large))
            for ((width, height, layout) in layouts) {
                assertEquals(layout, TonearmWidget.layout(width, height, false))
                val view = TonearmWidget.fill(context, layout, playing).apply(context, parent) as ViewGroup
                size(view, width, height)
                for (id in listOf(R.id.widget_previous, R.id.widget_play, R.id.widget_next)) checkControl(view, id)
                assertEquals("Pause", view.findViewById<View>(R.id.widget_play).contentDescription)
                if (layout != R.layout.widget_small) {
                    assertEquals("Song", view.findViewById<TextView>(R.id.widget_title).text.toString())
                    assertTrue(view.findViewById<ImageView>(R.id.widget_art).hasOnClickListeners())
                }
                if (layout == R.layout.widget_large) {
                    assertEquals("Artist · Album", view.findViewById<TextView>(R.id.widget_subtitle).text.toString())
                    assertEquals(playing.signal.text, view.findViewById<TextView>(R.id.widget_signal).text.toString())
                }
                TonearmWidget.fill(context, layout, playing.copy(playing = false, cover = null)).reapply(context, view)
                assertEquals("Play", view.findViewById<View>(R.id.widget_play).contentDescription)
                if (layout != R.layout.widget_small) assertNull(view.findViewById<ImageView>(R.id.widget_art).drawable)
                val empty = TonearmWidget.fill(context, TonearmWidget.layout(width, height, true), null)
                    .apply(context, parent) as ViewGroup
                size(empty, width, height)
                checkControl(empty, R.id.widget_open)
                assertNull(empty.findViewById<View>(R.id.widget_play))
            }
            assertNotNull(TonearmWidget.views(context, playing, Bundle.EMPTY).apply(context, parent))
            assertNotNull(TonearmWidget.views(context, null, Bundle.EMPTY).apply(context, parent))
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
            awaitState { view.findViewById<View>(R.id.widget_open) != null }
            fun event(json: String) = PlaybackService.update(context, JSONObject(json))
            event("""{"type":"track","title":"Test song","artist":"Artist","album":"Album"}""")
            event("""{"type":"state","state":"playing","castMode":"shared"}""")
            awaitState { view.findViewById<View>(R.id.widget_play)?.contentDescription == "Pause" }
            event("""{"type":"signal","signal":{"status":"modified","text":"Modified · 48 kHz / 16-bit"}}""")
            event("""{"type":"state","state":"paused","castMode":"shared"}""")
            awaitState { view.findViewById<View>(R.id.widget_play)?.contentDescription == "Play" &&
                PlaybackService.widgetState()?.signal?.status == "modified" }
            event("""{"type":"state","state":"stopped"}""")
            awaitState { view.findViewById<View>(R.id.widget_open) != null &&
                view.findViewById<View>(R.id.widget_play) == null }
        } finally {
            PlaybackService.update(context, JSONObject("""{"type":"state","state":"stopped"}"""))
            instrumentation.runOnMainSync { host.stopListening() }
            host.deleteHost()
        }
    }
}
