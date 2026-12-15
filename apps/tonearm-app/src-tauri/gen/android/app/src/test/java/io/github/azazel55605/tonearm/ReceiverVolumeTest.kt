package io.github.azazel55605.tonearm

import android.media.AudioManager
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ReceiverVolumeTest {
    @Test fun adjustKeysUseRelativeStepsAndOnlyToggleKnownMuteState() {
        assertEquals("louder" to 0L, receiverAdjustment(AudioManager.ADJUST_RAISE, null))
        assertEquals("quieter" to 0L, receiverAdjustment(AudioManager.ADJUST_LOWER, false))
        assertEquals("mute" to 1L, receiverAdjustment(AudioManager.ADJUST_TOGGLE_MUTE, false))
        assertEquals("mute" to 0L, receiverAdjustment(AudioManager.ADJUST_TOGGLE_MUTE, true))
        assertNull(receiverAdjustment(AudioManager.ADJUST_TOGGLE_MUTE, null))
        assertNull(receiverAdjustment(AudioManager.ADJUST_SAME, true))
    }
}
