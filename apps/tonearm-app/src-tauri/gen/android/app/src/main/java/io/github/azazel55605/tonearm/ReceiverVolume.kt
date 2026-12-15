package io.github.azazel55605.tonearm

import android.media.AudioManager
import android.media.VolumeProvider
import android.view.KeyEvent

/** Repeated presses remain relative until the shared host reads the speaker.
 * The session id travels with every callback, including delayed system callbacks. */
internal fun receiverAdjustment(direction: Int, muted: Boolean?): Pair<String, Long>? = when (direction) {
    AudioManager.ADJUST_RAISE -> "louder" to 0L
    AudioManager.ADJUST_LOWER -> "quieter" to 0L
    AudioManager.ADJUST_MUTE -> if (muted != null) "mute" to 1L else null
    AudioManager.ADJUST_UNMUTE -> if (muted != null) "mute" to 0L else null
    AudioManager.ADJUST_TOGGLE_MUTE -> muted?.let { "mute" to if (it) 0L else 1L }
    else -> null
}

internal class ReceiverVolume(val id: String, level: Int, @Volatile var muted: Boolean?) :
    VolumeProvider(VOLUME_CONTROL_ABSOLUTE, 100, level) {
    override fun onSetVolumeTo(volume: Int) {
        AudioBridge.control("volume:$id", volume.coerceIn(0, 100).toLong())
    }

    override fun onAdjustVolume(direction: Int) {
        val (action, value) = receiverAdjustment(direction, muted) ?: return
        AudioBridge.control("$action:$id", value)
    }

    fun key(event: KeyEvent): Boolean {
        val direction = when (event.keyCode) {
            KeyEvent.KEYCODE_VOLUME_UP -> AudioManager.ADJUST_RAISE
            KeyEvent.KEYCODE_VOLUME_DOWN -> AudioManager.ADJUST_LOWER
            KeyEvent.KEYCODE_VOLUME_MUTE -> AudioManager.ADJUST_TOGGLE_MUTE
            else -> return false
        }
        if (event.action == KeyEvent.ACTION_DOWN &&
            (direction != AudioManager.ADJUST_TOGGLE_MUTE || event.repeatCount == 0)) {
            onAdjustVolume(direction)
        }
        return true
    }
}
