package com.tonearm.player

import android.Manifest
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Bundle
import android.os.SystemClock
import android.util.Size
import android.view.View
import android.widget.TextView
import androidx.activity.ComponentActivity
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.CameraState
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.content.ContextCompat
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.util.concurrent.Executors

/** Open only from a tap. The activity owns the camera and returns a code, never a photo. */
class CardScannerActivity : ComponentActivity() {
    private val worker = Executors.newSingleThreadExecutor()
    private val decoder = MusicCardDecoder()
    private var analysis: ImageAnalysis? = null
    private val permission = registerForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
        if (allowed) startCamera() else fail(R.string.card_camera_denied)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.music_card_scanner)
        ViewCompat.setOnApplyWindowInsetsListener(findViewById(R.id.card_scanner)) { view, insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout())
            view.setPadding(bars.left, bars.top, bars.right, bars.bottom)
            insets
        }
        findViewById<View>(R.id.card_cancel).setOnClickListener { finish() }
        if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
            startCamera()
        } else if (savedInstanceState == null) {
            permission.launch(Manifest.permission.CAMERA)
        }
    }

    private fun fail(message: Int) {
        if (isFinishing || isDestroyed) return
        setResult(RESULT_FIRST_USER, Intent().putExtra("error", getString(message)))
        finish()
    }

    private fun startCamera() {
        val main = ContextCompat.getMainExecutor(this)
        val future = try {
            ProcessCameraProvider.getInstance(this)
        } catch (_: Exception) {
            return fail(R.string.card_camera_error)
        }
        future.addListener({
            if (isDestroyed || isFinishing) return@addListener
            try {
                val provider = future.get()
                val selector = if (provider.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA))
                    CameraSelector.DEFAULT_BACK_CAMERA else CameraSelector.DEFAULT_FRONT_CAMERA
                val view = findViewById<PreviewView>(R.id.card_camera)
                val preview = Preview.Builder().build()
                preview.setSurfaceProvider(view.surfaceProvider)
                // A wallet card's QR is small. Keep enough detail
                // for its rounded dots without asking for a full still image.
                val resolution = ResolutionSelector.Builder()
                    .setResolutionStrategy(ResolutionStrategy(
                        Size(1280, 960), ResolutionStrategy.FALLBACK_RULE_CLOSEST_LOWER_THEN_HIGHER
                    )).build()
                val frames = ImageAnalysis.Builder()
                    .setResolutionSelector(resolution)
                    .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                    .build()
                analysis = frames
                var nextFrame = 0L
                frames.setAnalyzer(worker) { frame ->
                    val text = try {
                        val now = SystemClock.elapsedRealtime()
                        if (now < nextFrame) return@setAnalyzer
                        nextFrame = now + 120
                        val y = frame.planes[0]
                        decoder.decode(y.buffer, y.rowStride, frame.width, frame.height)
                    } catch (_: Exception) {
                        main.execute { fail(R.string.card_camera_error) }
                        null
                    } finally {
                        frame.close()
                    }
                    if (text != null) main.execute {
                        if (!isDestroyed && !isFinishing) {
                            frames.clearAnalyzer()
                            setResult(RESULT_OK, Intent().putExtra("card", text))
                            finish()
                        }
                    }
                }
                val camera = provider.bindToLifecycle(this, selector, preview, frames)
                camera.cameraInfo.cameraState.observe(this) { state ->
                    if (state.error != null) fail(R.string.card_camera_error)
                    else if (state.type == CameraState.Type.OPEN) {
                        findViewById<TextView>(R.id.card_prompt).setText(R.string.card_scan_prompt)
                    }
                }
            } catch (_: Exception) {
                fail(R.string.card_camera_error)
            }
        }, main)
    }

    override fun onDestroy() {
        analysis?.clearAnalyzer()
        worker.shutdown()
        super.onDestroy()
    }
}
