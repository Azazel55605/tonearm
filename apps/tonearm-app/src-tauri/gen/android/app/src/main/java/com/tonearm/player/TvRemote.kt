package com.tonearm.player

import android.app.Activity
import android.content.res.Configuration
import android.view.KeyEvent
import android.webkit.WebView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat

internal fun isTelevision(uiMode: Int, leanback: Boolean) =
    uiMode and Configuration.UI_MODE_TYPE_MASK == Configuration.UI_MODE_TYPE_TELEVISION || leanback

// Only these constant names cross into the page. Back, media, volume and
// text composed by the system keyboard continue through their usual paths.
internal fun tvKey(code: Int): String? = when (code) {
    KeyEvent.KEYCODE_DPAD_LEFT -> "ArrowLeft"
    KeyEvent.KEYCODE_DPAD_RIGHT -> "ArrowRight"
    KeyEvent.KEYCODE_DPAD_UP -> "ArrowUp"
    KeyEvent.KEYCODE_DPAD_DOWN -> "ArrowDown"
    KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER,
    KeyEvent.KEYCODE_NUMPAD_ENTER, KeyEvent.KEYCODE_BUTTON_A -> "Enter"
    else -> null
}

/** Android can consume the D-pad to move between native views before a WebView
 * ever sees it. Give the app one event per press, including directional repeats. */
internal class TvRemote(private val activity: Activity, private val web: WebView) {
    private val login = TvLoginEditor(activity)

    init {
        web.isFocusable = true
        web.isFocusableInTouchMode = true
        web.post { web.requestFocus() }
        login.attach(web)
    }

    fun dispose() = login.dispose()

    fun dispatch(event: KeyEvent): Boolean {
        if (event.flags and KeyEvent.FLAG_SOFT_KEYBOARD != 0 || !event.hasNoModifiers()) return false
        val key = tvKey(event.keyCode) ?: return false
        // A TV keyboard uses real D-pad events, too. Never blur the editor by
        // treating those keys as navigation in the page behind the keyboard.
        if (login.showing || !web.hasWindowFocus() ||
            ViewCompat.getRootWindowInsets(web)?.isVisible(WindowInsetsCompat.Type.ime()) == true
        ) return false
        if (event.action != KeyEvent.ACTION_DOWN || (key == "Enter" && event.repeatCount != 0)) return true
        if (!web.hasFocus()) web.requestFocus()
        web.evaluateJavascript("window.__tonearmTVKey?.('$key')") { result ->
            // Only OK on an editable field requests the IME. Wait for Chromium
            // to attach the input connection for the newly focused field.
            if (result == "true") web.postOnAnimation {
                if (web.hasWindowFocus() && web.hasFocus()) {
                    WindowCompat.getInsetsController(activity.window, web).show(WindowInsetsCompat.Type.ime())
                }
            }
        }
        return true
    }
}
