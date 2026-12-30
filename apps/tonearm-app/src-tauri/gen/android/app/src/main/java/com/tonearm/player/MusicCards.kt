package com.tonearm.player

import android.content.Context
import android.content.Intent
import android.nfc.NdefMessage
import android.nfc.NdefRecord
import android.nfc.NfcAdapter
import android.nfc.Tag
import android.nfc.tech.Ndef
import android.nfc.tech.NdefFormatable
import android.os.Handler
import android.os.Looper
import android.print.PrintAttributes
import android.print.PrintManager
import android.webkit.WebView
import android.webkit.WebViewClient
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.GoogleApiAvailability
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import org.json.JSONObject
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference
import kotlin.math.roundToInt

/** A scan only opens a preview. Neither intents nor tag data can supply a server or an output. */
internal object MusicCards {
    private val reference = Regex("tonearm://card/([0-9a-f]{32})")
    private val pending = AtomicReference<JSONObject?>()
    private val main = Handler(Looper.getMainLooper())
    private var writer: Writer? = null

    private fun emit(type: String, id: String? = null, message: String? = null) {
        pending.set(JSONObject().put("type", type).put("id", id).put("message", message))
        AudioBridge.musicCardChanged()
    }

    private fun scanned(raw: String?) {
        val match = raw?.let { reference.matchEntire(it) }
        if (match == null) emit("error", message = "Scan a Tonearm music card.")
        else emit("preview", match.groupValues[1])
    }

    fun accept(intent: Intent?) {
        if (intent?.action == Intent.ACTION_VIEW || intent?.action == NfcAdapter.ACTION_NDEF_DISCOVERED) {
            if (intent.data?.scheme == "tonearm") scanned(intent.dataString)
        }
    }

    fun request(screen: MainActivity?, data: String): String {
        val request = JSONObject(data)
        val type = request.getString("type")
        if (type == "take") return (pending.getAndSet(null) ?: JSONObject()).toString()
        if (screen == null) return JSONObject().put("error", "Open Tonearm first.").toString()
        if (type == "status") {
            val nfc = NfcAdapter.getDefaultAdapter(screen)
            val scanner = GoogleApiAvailability.getInstance().isGooglePlayServicesAvailable(screen)
            return JSONObject().put("scanner", scanner == ConnectionResult.SUCCESS)
                .put("nfc", nfc != null).put("enabled", nfc?.isEnabled == true).toString()
        }
        main.post {
            try {
                check(!screen.isFinishing && !screen.isDestroyed) { "Open Tonearm first." }
                when (type) {
                    "cancel" -> leave(screen)
                    "scan" -> {
                        leave(screen)
                        val options = GmsBarcodeScannerOptions.Builder()
                            .setBarcodeFormats(Barcode.FORMAT_QR_CODE).build()
                        GmsBarcodeScanning.getClient(screen, options).startScan()
                            .addOnSuccessListener { scanned(it.rawValue) }
                            .addOnCanceledListener { emit("cancelled") }
                            .addOnFailureListener { emit("error", message = "Can't open the QR scanner. Check Google Play services or paste the card link.") }
                    }
                    "write" -> begin(screen, request)
                    "print" -> printCards(screen, request)
                }
            } catch (e: Exception) {
                emit("error", message = e.message ?: "Couldn't open the card tool.")
            }
        }
        return "{}"
    }

    private class Writer(val screen: MainActivity, val adapter: NfcAdapter) {
        val claimed = AtomicBoolean()
    }

    private fun begin(screen: MainActivity, request: JSONObject) {
        check(writer == null) { "Finish writing the current tag first." }
        val id = request.getString("id")
        val uri = "tonearm://card/$id"
        require(reference.matches(uri)) { "Invalid card." }
        val adapter = NfcAdapter.getDefaultAdapter(screen)
        check(adapter != null && adapter.isEnabled && screen.hasWindowFocus()) { "Enable NFC and keep Tonearm open." }
        val session = Writer(screen, adapter)
        val flags = NfcAdapter.FLAG_READER_NFC_A or NfcAdapter.FLAG_READER_NFC_B or
            NfcAdapter.FLAG_READER_NFC_F or NfcAdapter.FLAG_READER_NFC_V
        adapter.enableReaderMode(screen, { tag ->
            if (!session.claimed.compareAndSet(false, true)) return@enableReaderMode
            // Android dispatches this callback off the main thread.
            val result = runCatching { write(tag, uri, request.optBoolean("replace")) }
            main.post {
                close(session)
                result.fold({ emit("written", id) },
                    { emit("error", message = it.message ?: "Couldn't write this NFC tag.") })
            }
        }, flags, null)
        writer = session
        main.postDelayed({ if (writer === session) leave(screen) }, 30000)
        emit("waiting", id)
    }

    private fun close(session: Writer) {
        if (writer !== session) return
        writer = null
        runCatching { session.adapter.disableReaderMode(session.screen) }
    }

    fun leave(screen: MainActivity) {
        val session = writer ?: return
        if (session.screen !== screen) return
        close(session)
        if (session.claimed.compareAndSet(false, true)) emit("cancelled")
    }

    private fun write(tag: Tag, uri: String, replace: Boolean) {
        val message = NdefMessage(NdefRecord.createUri(uri))
        val ndef = Ndef.get(tag)
        if (ndef == null) {
            val blank = NdefFormatable.get(tag) ?: error("Choose a writable NDEF tag.")
            blank.use { it.connect(); it.format(message) }
            return
        }
        ndef.use {
            it.connect()
            check(it.isWritable && it.maxSize >= message.toByteArray().size) { "The tag is read-only or too small." }
            val records = it.ndefMessage?.records.orEmpty()
            val empty = records.isEmpty() || (records.size == 1 && records[0].tnf == NdefRecord.TNF_EMPTY)
            if (!empty) {
                check(records.size == 1 && reference.matches(records[0].toUri()?.toString().orEmpty())) {
                    "This tag contains other data. Choose a blank sticker."
                }
                check(replace) { "This sticker already has a Tonearm card. Confirm replacement first." }
            }
            it.writeNdefMessage(message)
            check(it.ndefMessage == message) { "Can't verify the write. Scan the sticker to check it." }
        }
    }

    private fun printCards(screen: MainActivity, request: JSONObject) {
        val width = request.getDouble("width")
        val height = request.getDouble("height")
        require(width in 50.0..220.0 && height in 50.0..300.0)
        val paper = PrintAttributes.MediaSize("tonearm", "Music cards",
            (width / 0.0254).roundToInt(), (height / 0.0254).roundToInt())
        val view = WebView(screen)
        view.settings.blockNetworkLoads = true
        view.settings.allowFileAccess = false
        view.settings.allowContentAccess = false
        view.webViewClient = object : WebViewClient() {
            override fun onPageFinished(v: WebView, url: String) {
                v.webViewClient = WebViewClient()
                val manager = screen.getSystemService(Context.PRINT_SERVICE) as PrintManager
                val job = manager.print("Tonearm music cards", v.createPrintDocumentAdapter("Tonearm music cards"),
                    PrintAttributes.Builder().setMediaSize(paper).setMinMargins(PrintAttributes.Margins.NO_MARGINS).build())
                fun release() {
                    if (job.isStarted || job.isQueued || job.isCompleted || job.isCancelled || job.isFailed || screen.isDestroyed) v.destroy()
                    else main.postDelayed({ release() }, 1000)
                }
                main.postDelayed({ release() }, 1000)
            }
        }
        view.loadDataWithBaseURL(null, request.getString("html"), "text/html", "UTF-8", null)
    }
}
