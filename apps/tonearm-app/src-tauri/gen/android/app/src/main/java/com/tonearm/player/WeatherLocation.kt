package com.tonearm.player

import android.Manifest
import android.annotation.SuppressLint
import android.content.pm.PackageManager
import android.location.LocationManager
import android.os.CancellationSignal
import android.os.Looper
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import androidx.core.location.LocationManagerCompat
import org.json.JSONObject
import java.util.concurrent.CompletableFuture
import java.util.concurrent.TimeUnit

/** Foreground, one coarse fix for an explicit weather request. No background permission. */
internal class WeatherLocation(private val activity: MainActivity) {
    private var pending: CompletableFuture<String>? = null
    private var cancellation: CancellationSignal? = null
    private val permission = activity.registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        pending?.let { if (granted) locate(it) else cancel() }
    }

    /** Runs on a blocking Rust worker. Only UI operations run on the main thread. */
    fun read(): String {
        if (Looper.myLooper() == Looper.getMainLooper()) return "{}"
        val job = CompletableFuture<String>()
        activity.runOnUiThread {
            if (job.isDone || activity.isFinishing || activity.isDestroyed || pending != null) {
                job.complete("{}")
                return@runOnUiThread
            }
            pending = job
            try {
                val coarse = Manifest.permission.ACCESS_COARSE_LOCATION
                if (activity.checkSelfPermission(coarse) == PackageManager.PERMISSION_GRANTED) locate(job)
                else permission.launch(coarse)
            } catch (_: RuntimeException) { cancel() }
        }
        return try { job.get(25, TimeUnit.SECONDS) } catch (_: Exception) { "{}" }
        finally {
            job.cancel(false)
            activity.runOnUiThread { if (pending === job) cancel() }
        }
    }

    @SuppressLint("MissingPermission")
    private fun locate(job: CompletableFuture<String>) {
        if (job.isDone) return
        try {
            val manager = activity.getSystemService(LocationManager::class.java)
            val provider = listOf("fused", LocationManager.NETWORK_PROVIDER)
                .firstOrNull { manager?.isProviderEnabled(it) == true }
            if (manager == null || provider == null) { cancel(); return }
            val signal = CancellationSignal()
            cancellation = signal
            LocationManagerCompat.getCurrentLocation(manager, provider, signal, ContextCompat.getMainExecutor(activity)) { fix ->
                if (pending === job) {
                    job.complete(if (fix == null) "{}" else JSONObject()
                        .put("latitude", fix.latitude).put("longitude", fix.longitude).toString())
                    pending = null
                    cancellation = null
                }
            }
        } catch (_: RuntimeException) { cancel() }
    }

    fun cancel() {
        pending?.complete("{}")
        pending = null
        cancellation?.cancel()
        cancellation = null
    }
}
