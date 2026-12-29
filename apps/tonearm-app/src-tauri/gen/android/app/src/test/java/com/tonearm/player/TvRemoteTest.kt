package com.tonearm.player

import android.text.InputType
import android.content.res.Configuration
import android.view.KeyEvent
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TvRemoteTest {
    @Test fun televisionsAreIdentifiedWithoutUsingScreenSizeOrOrientation() {
        assertEquals(true, isTelevision(Configuration.UI_MODE_TYPE_TELEVISION or Configuration.UI_MODE_NIGHT_YES, false))
        assertEquals(true, isTelevision(Configuration.UI_MODE_TYPE_NORMAL, true))
        assertEquals(false, isTelevision(Configuration.UI_MODE_TYPE_NORMAL or Configuration.UI_MODE_NIGHT_YES, false))
        assertEquals(false, isTelevision(Configuration.UI_MODE_TYPE_CAR, false))
    }

    @Test fun loginFieldsUseTheRightKeyboardAndMaskOnlyThePassword() {
        assertEquals(InputType.TYPE_TEXT_VARIATION_URI, LoginField.from("address")?.variation)
        assertEquals(InputType.TYPE_TEXT_VARIATION_NORMAL, LoginField.from("username")?.variation)
        assertEquals(InputType.TYPE_TEXT_VARIATION_PASSWORD, LoginField.from("password")?.variation)
        assertEquals(InputType.TYPE_TEXT_VARIATION_NORMAL, LoginField.from("search")?.variation)
        assertEquals(InputType.TYPE_TEXT_VARIATION_URI, LoginField.from("lightAddress")?.variation)
        assertEquals(InputType.TYPE_TEXT_VARIATION_NORMAL, LoginField.from("lightName")?.variation)
        assertEquals(InputType.TYPE_TEXT_VARIATION_NORMAL, LoginField.from("queueName")?.variation)
        assertNull(LoginField.from("other"))
    }

    @Test fun remoteKeysUseThePageNavigationNames() {
        assertEquals("ArrowUp", tvKey(KeyEvent.KEYCODE_DPAD_UP))
        assertEquals("ArrowDown", tvKey(KeyEvent.KEYCODE_DPAD_DOWN))
        assertEquals("ArrowLeft", tvKey(KeyEvent.KEYCODE_DPAD_LEFT))
        assertEquals("ArrowRight", tvKey(KeyEvent.KEYCODE_DPAD_RIGHT))
        for (code in listOf(KeyEvent.KEYCODE_DPAD_CENTER, KeyEvent.KEYCODE_ENTER,
            KeyEvent.KEYCODE_NUMPAD_ENTER, KeyEvent.KEYCODE_BUTTON_A)) {
            assertEquals("Enter", tvKey(code))
        }
    }

    @Test fun otherKeysStayWithTheSystemAndPlayer() {
        for (code in listOf(KeyEvent.KEYCODE_BACK, KeyEvent.KEYCODE_HOME, KeyEvent.KEYCODE_A,
            KeyEvent.KEYCODE_DEL, KeyEvent.KEYCODE_VOLUME_UP, KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE)) {
            assertNull(tvKey(code))
        }
    }
}
