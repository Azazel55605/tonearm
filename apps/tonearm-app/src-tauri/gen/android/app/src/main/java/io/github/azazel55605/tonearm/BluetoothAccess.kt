package io.github.azazel55605.tonearm

import android.Manifest
import android.app.Activity
import android.companion.*
import android.content.IntentSender
import android.os.Build
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import java.lang.ref.WeakReference
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit

/** User-initiated per-headphone access. Only the foreground activity owns permission launchers. */
internal class BluetoothAccess(private val activity: MainActivity) {
    private var result: CompletableFuture<String?>? = null
    private val nearby =
        activity.registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
            finish(
                if (granted) null
                else "Nearby devices permission is required to manage a Bluetooth profile."
            )
        }
    private val chooser =
        activity.registerForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) {
            finish(
                if (it.resultCode == Activity.RESULT_OK) null
                else "Headphone authorization was cancelled."
            )
        }

    fun attach() {
        current = WeakReference(this)
    }

    fun detach() {
        if (current.get() === this) current.clear()
        finish("Tonearm left the authorization screen.")
    }

    private fun finish(message: String?) {
        result?.complete(message)
        result = null
    }

    private fun run(action: (CompletableFuture<String?>) -> Unit): String? {
        val future = CompletableFuture<String?>()
        activity.runOnUiThread {
            if (activity.isFinishing || activity.isDestroyed || result != null) {
                future.complete("Open Tonearm and finish any pending device prompt.")
            } else {
                result = future
                try {
                    action(future)
                } catch (e: Exception) {
                    finish(e.message ?: "Android could not open the device prompt.")
                }
            }
        }
        return try {
            future.get(120, TimeUnit.SECONDS)
        } catch (_: java.util.concurrent.TimeoutException) {
            activity.runOnUiThread {
                if (result === future) finish("Device authorization expired.")
            }
            "Device authorization expired."
        }
    }

    private fun choose(address: String, future: CompletableFuture<String?>) {
        if (Build.VERSION.SDK_INT < 33) {
            finish("Codec profiles require Android 13 or later.")
            return
        }
        val filter = BluetoothDeviceFilter.Builder().setAddress(address).build()
        val request =
            AssociationRequest.Builder().addDeviceFilter(filter).setSingleDevice(true).build()
        activity
            .getSystemService(CompanionDeviceManager::class.java)
            .associate(
                request,
                activity.mainExecutor,
                object : CompanionDeviceManager.Callback() {
                    override fun onAssociationPending(sender: IntentSender) {
                        if (result === future)
                            runCatching {
                                    chooser.launch(IntentSenderRequest.Builder(sender).build())
                                }
                                .onFailure {
                                    finish("Android could not open the headphone chooser.")
                                }
                    }

                    override fun onAssociationCreated(info: AssociationInfo) {
                        if (
                            result === future &&
                                info.deviceMacAddress?.toString().equals(address, true)
                        )
                            finish(null)
                    }

                    override fun onFailure(error: CharSequence?) {
                        if (result === future)
                            finish(error?.toString() ?: "Headphone authorization failed.")
                    }
                },
            )
    }

    companion object {
        @Volatile private var current = WeakReference<BluetoothAccess>(null)

        fun requestPermission(): String? {
            val a = current.get() ?: return "Open Tonearm to grant Nearby devices permission."
            return a.run { a.nearby.launch(Manifest.permission.BLUETOOTH_CONNECT) }
        }

        fun associate(address: String): String? {
            val a = current.get() ?: return "Open Tonearm to authorize the headphones."
            return a.run { a.choose(address, it) }
        }
    }
}
