package com.tonearm.player

import android.app.Activity
import android.text.InputType
import android.view.KeyEvent
import android.view.WindowManager
import android.view.inputmethod.EditorInfo
import android.webkit.WebView
import android.widget.FrameLayout
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.widget.AppCompatEditText
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import org.json.JSONObject

internal enum class LoginField(val title: Int, val variation: Int) {
    Address(R.string.tv_server_address, InputType.TYPE_TEXT_VARIATION_URI),
    Username(R.string.tv_username, InputType.TYPE_TEXT_VARIATION_NORMAL),
    Password(R.string.tv_password, InputType.TYPE_TEXT_VARIATION_PASSWORD),
    LightAddress(R.string.tv_light_address, InputType.TYPE_TEXT_VARIATION_URI),
    LightName(R.string.tv_light_name, InputType.TYPE_TEXT_VARIATION_NORMAL),
    QueueName(R.string.tv_queue_name, InputType.TYPE_TEXT_VARIATION_NORMAL),
    Search(R.string.tv_search, InputType.TYPE_TEXT_VARIATION_NORMAL);

    companion object {
        fun from(name: String) = when (name) {
            "address" -> Address
            "username" -> Username
            "password" -> Password
            "lightAddress" -> LightAddress
            "lightName" -> LightName
            "queueName" -> QueueName
            "search" -> Search
            else -> null
        }
    }
}

/** Give each TV login edit its own input connection. Chromium never focuses
 * the underlying field or competes with the TV keyboard for D-pad presses. */
internal class TvLoginEditor(private val activity: Activity) {
    private var dialog: AlertDialog? = null
    val showing get() = dialog != null

    fun attach(web: WebView) {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) return
        // Only the bundled Tauri page can ask for credentials. Reply to that
        // document directly without interpolating the text into JavaScript.
        val origins = setOf("https://tauri.localhost", "http://tauri.localhost")
        WebViewCompat.addWebMessageListener(web, "__tonearmTVInput", origins) { _, msg, _, main, reply ->
            if (!main || showing || activity.isFinishing || activity.isDestroyed) return@addWebMessageListener
            val data = runCatching { JSONObject(msg.data ?: "") }.getOrNull() ?: return@addWebMessageListener
            val field = LoginField.from(data.optString("field")) ?: return@addWebMessageListener
            open(field, data.optString("value")) { value ->
                reply.postMessage(if (value == null) "null" else JSONObject.quote(value))
            }
        }
    }

    private fun open(field: LoginField, initial: String, reply: (String?) -> Unit) {
        val builder = MaterialAlertDialogBuilder(activity)
        val input = AppCompatEditText(builder.context).apply {
            isSingleLine = true
            isSaveEnabled = false
            inputType = InputType.TYPE_CLASS_TEXT or field.variation or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
            imeOptions = EditorInfo.IME_ACTION_DONE or EditorInfo.IME_FLAG_NO_EXTRACT_UI or
                EditorInfo.IME_FLAG_NO_FULLSCREEN or EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
            setHint(field.title)
            setText(initial)
            setSelection(length())
        }
        val frame = FrameLayout(builder.context).apply {
            val padding = resources.getDimensionPixelSize(R.dimen.ta_space_6)
            setPadding(padding, 0, padding, 0)
            addView(input, FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.WRAP_CONTENT)
        }
        var accepted = false
        val editor = builder.setTitle(field.title)
            .setView(frame)
            .setNegativeButton(android.R.string.cancel, null)
            .setPositiveButton(android.R.string.ok) { _, _ -> accepted = true }
            .create()
        dialog = editor
        input.setOnEditorActionListener { _, action, event ->
            val enter = event?.keyCode == KeyEvent.KEYCODE_ENTER || event?.keyCode == KeyEvent.KEYCODE_NUMPAD_ENTER
            if (action != EditorInfo.IME_ACTION_DONE && !enter) return@setOnEditorActionListener false
            if (event == null || event.action == KeyEvent.ACTION_DOWN) {
                accepted = true
                editor.dismiss()
            }
            true
        }
        editor.setOnDismissListener {
            if (dialog !== editor) return@setOnDismissListener
            dialog = null
            reply(if (accepted) input.text.toString() else null)
        }
        editor.window?.setSoftInputMode(
            WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE or
                WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE
        )
        editor.setOnShowListener {
            input.requestFocus()
            input.post {
                if (editor.isShowing) editor.window?.let {
                    WindowCompat.getInsetsController(it, input).show(WindowInsetsCompat.Type.ime())
                }
            }
        }
        editor.show()
    }

    fun dispose() {
        val active = dialog
        dialog = null
        active?.dismiss()
    }
}
