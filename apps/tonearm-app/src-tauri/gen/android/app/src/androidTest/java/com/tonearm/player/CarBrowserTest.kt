package com.tonearm.player

import android.content.ComponentName
import android.content.Intent
import android.media.MediaMetadata
import android.media.browse.MediaBrowser
import android.media.browse.MediaBrowser.MediaItem
import android.media.session.MediaController
import android.media.session.PlaybackState
import android.os.Bundle
import android.os.SystemClock
import android.service.media.MediaBrowserService.BrowserRoot
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** Bind exactly as the car does, with no Activity or WebView. */
@RunWith(AndroidJUnit4::class)
class CarBrowserTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()
    private val context = instrumentation.targetContext
    private lateinit var browser: MediaBrowser

    private fun connected(hints: Bundle? = null, block: (MediaController) -> Unit) {
        val ready = CountDownLatch(1)
        instrumentation.runOnMainSync {
            browser = MediaBrowser(context, ComponentName(context, CarBrowserService::class.java),
                object : MediaBrowser.ConnectionCallback() {
                    override fun onConnected() = ready.countDown()
                    override fun onConnectionFailed() = ready.countDown()
                }, hints)
            browser.connect()
        }
        try {
            assertTrue("Browser timed out", ready.await(12, TimeUnit.SECONDS))
            assertTrue(browser.isConnected)
            block(MediaController(context, browser.sessionToken))
        } finally {
            instrumentation.runOnMainSync { browser.disconnect() }
        }
    }

    private fun children(parent: String): List<MediaItem> {
        val ready = CountDownLatch(1)
        var rows: List<MediaItem>? = null
        instrumentation.runOnMainSync {
            browser.subscribe(parent, object : MediaBrowser.SubscriptionCallback() {
                override fun onChildrenLoaded(id: String, items: MutableList<MediaItem>) {
                    rows = items
                    ready.countDown()
                }
                override fun onError(id: String) = ready.countDown()
            })
        }
        assertTrue("Browse timed out", ready.await(12, TimeUnit.SECONDS))
        instrumentation.runOnMainSync { browser.unsubscribe(parent) }
        return checkNotNull(rows) { "Could not read the music list" }
    }

    @Test fun coldBrowserHasOneSessionAndFourBrowsableTabs() = connected { controller ->
        val tabs = children(browser.root)
        assertEquals(listOf("home", "library", "offline", "streaming"), tabs.map { it.mediaId })
        assertTrue(tabs.all { it.isBrowsable && !it.isPlayable && it.description.iconUri != null })
        assertTrue(children("offline").any { it.mediaId == "device" })
        assertTrue(children("device").any { it.description.title == "Folders" })
        val state = checkNotNull(controller.playbackState)
        assertTrue(state.actions and PlaybackState.ACTION_PLAY_FROM_MEDIA_ID != 0L)
        assertTrue(state.actions and PlaybackState.ACTION_PLAY_FROM_SEARCH != 0L)
        assertNotEquals(PlaybackState.STATE_PLAYING, state.state)
    }

    @Test fun offlineHintOpensLocalMusic() = connected(Bundle().apply {
        putBoolean(BrowserRoot.EXTRA_OFFLINE, true)
    }) {
        assertEquals("offline", browser.root)
        assertTrue(children(browser.root).any { it.mediaId == "device" })
    }

    private fun waitFor(description: String, predicate: () -> Boolean) {
        val end = SystemClock.elapsedRealtime() + 12000
        while (!predicate()) {
            assertTrue(description, SystemClock.elapsedRealtime() < end)
            SystemClock.sleep(80)
        }
    }

    private fun openPhone(): MainActivity {
        fun loaded(view: View): Boolean = when (view) {
            is WebView -> view.progress == 100 && view.url?.contains("tauri.localhost") == true
            is ViewGroup -> (0 until view.childCount).any { loaded(view.getChildAt(it)) }
            else -> false
        }
        val activity = instrumentation.startActivitySync(
            Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        ) as MainActivity
        waitFor("Phone WebView loaded") {
            var ready = false
            instrumentation.runOnMainSync { ready = loaded(activity.window.decorView) }
            ready
        }
        return activity
    }

    // Only on a dedicated test install with a two-song album supplied by the tester.
    @Test fun playByIdTransportAndVoice() {
        val album = InstrumentationRegistry.getArguments().getString("carTestAlbum")
        assumeTrue(album != null)
        connected { controller ->
            val albums = children("library").first { it.description.title == "Albums" }
            val record = children(albums.mediaId!!).first { it.description.title == album }
            val songs = children(record.mediaId!!)
            val controls = controller.transportControls
            fun playing(index: Int) = checkNotNull(controller.playbackState).state == PlaybackState.STATE_PLAYING &&
                controller.metadata?.getString(MediaMetadata.METADATA_KEY_TITLE) == songs[index].description.title
            try {
                controls.playFromMediaId(songs[0].mediaId!!, null)
                waitFor("Start first track") { playing(0) && checkNotNull(controller.playbackState).position > 0 }
                controls.pause()
                waitFor("Pause") { checkNotNull(controller.playbackState).state == PlaybackState.STATE_PAUSED }
                controls.play()
                waitFor("Resume") { playing(0) }
                controls.skipToNext()
                waitFor("Next") { playing(1) }
                waitFor("Publish queue") { controller.queue?.size == 2 }
                controls.skipToQueueItem(controller.queue!![0].queueId)
                waitFor("Queue selection") { playing(0) }
                controls.seekTo(5000L)
                waitFor("Seek") { checkNotNull(controller.playbackState).position >= 4800 }
                controls.skipToNext()
                waitFor("Next after seek") { playing(1) }
                controls.playFromSearch(songs[0].description.title.toString(), null)
                waitFor("Voice search") { playing(0) }
                assertTrue(checkNotNull(controller.playbackState).customActions.any { it.action == "repeat" })
                controls.sendCustomAction("repeat", null)
                waitFor("Repeat mode") { checkNotNull(controller.playbackState).customActions.any { it.name == "Repeat one" } }
                controls.sendCustomAction("shuffle", null)
                waitFor("Shuffle mode") { checkNotNull(controller.playbackState).customActions.any { it.name == "Turn shuffle off" } }
                if (InstrumentationRegistry.getArguments().getString("openPhone") == "true") {
                    val token = controller.sessionToken
                    val activity = openPhone()
                    instrumentation.runOnMainSync { activity.finish() }
                    waitFor("Phone window destroyed") { activity.isDestroyed }
                    assertTrue(playing(0))
                    val reopened = openPhone()
                    assertNotSame(activity, reopened)
                    val before = checkNotNull(controller.playbackState).position
                    waitFor("Phone reopens without replacing the active session") {
                        playing(0) && checkNotNull(controller.playbackState).position > before + 2000
                    }
                    assertEquals(token, browser.sessionToken)
                    assertTrue(children("home").any { it.isPlayable && it.mediaId == "resume" })
                }
            } finally {
                controls.stop()
                waitFor("Stop the test queue before disconnecting") {
                    controller.playbackState?.state == PlaybackState.STATE_STOPPED
                }
            }
        }
    }
}
