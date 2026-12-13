package io.github.azazel55605.tonearm

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class MediaExtrasTest {
    @Test
    fun favouriteThenShuffleWhilePlayingHere() {
        val actions = extraActions(Heart(on = false, enabled = true), shuffle = true, casting = false)
        assertEquals(listOf("favourite", "shuffle"), actions.map { it.command })
        assertEquals("Add to favourites", actions[0].label)
        assertEquals("Turn shuffle off", actions[1].label)
    }

    @Test
    fun receiversHideShuffleAndLockedHeartsHide() {
        assertEquals(emptyList<ExtraAction>(), extraActions(Heart(on = true, enabled = false), shuffle = false, casting = true))
        assertEquals("Remove from favourites", extraActions(Heart(on = true, enabled = true), false, true).single().label)
    }

    @Test
    fun readsTheHeartEvent() {
        assertEquals(Heart(on = true, enabled = false), Heart.read { it == "on" })
        assertEquals(Heart(on = false, enabled = true), Heart.read { it == "enabled" })
        assertNull(Heart.read(null))
    }

    @Test
    fun theTileFollowsThePlayer() {
        val track = WidgetPlayback("Song", "Artist", "Album", null, true, WidgetSignal.read(null))
        assertEquals(TileView(true, "Song", R.drawable.ic_widget_pause, "Pause"), TileView.of(track))
        assertEquals(TileView(false, "Song", R.drawable.ic_widget_play, "Play"), TileView.of(track.copy(playing = false)))
        assertEquals(TileView(false, null, R.drawable.ic_widget_play, "Open Tonearm"), TileView.of(null))
    }
}
