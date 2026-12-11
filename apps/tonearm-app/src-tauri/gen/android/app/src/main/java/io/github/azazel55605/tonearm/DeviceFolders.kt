package io.github.azazel55605.tonearm

import android.content.ContentResolver
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import androidx.activity.result.ActivityResultLauncher
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.CompletableFuture

/** The activity owns the picker. Catalog work and descriptor reads use the application resolver. */
internal object DeviceFolders {
    private val main = Handler(Looper.getMainLooper())
    private var launcher: ActivityResultLauncher<Uri?>? = null
    private var pending: CompletableFuture<Uri?>? = null

    @Synchronized fun attach(owner: ActivityResultLauncher<Uri?>) { launcher = owner }
    @Synchronized fun detach(owner: ActivityResultLauncher<Uri?>, finishing: Boolean) {
        if (launcher !== owner) return
        launcher = null
        if (finishing) complete(null)
    }
    @Synchronized fun complete(uri: Uri?) {
        pending?.complete(uri)
        pending = null
    }

    /** Called on a Rust blocking worker. Only launching the dialog needs the main thread. */
    fun pick(resolver: ContentResolver): String {
        val result = CompletableFuture<Uri?>()
        synchronized(this) {
            check(pending == null) { "A folder picker is already open." }
            pending = result
        }
        main.post {
            try {
                checkNotNull(launcher) { "Open Tonearm to choose a music folder." }.launch(null)
            } catch (e: Exception) {
                synchronized(this) { pending = null }
                result.completeExceptionally(e)
            }
        }
        val uri = result.get() ?: return "null"
        val id = DocumentsContract.getTreeDocumentId(uri)
        val document = DocumentsContract.buildDocumentUriUsingTree(uri, id)
        val name = resolver.query(document, arrayOf(Document.COLUMN_DISPLAY_NAME), null, null, null)?.use {
            if (it.moveToFirst()) it.getString(0) else null
        } ?: id.substringAfterLast('/').substringAfterLast(':')
        resolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
        return JSONObject().put("name", name).put("locator", uri.toString())
            .put("location", if (uri.authority == "com.android.externalstorage.documents") id else name).toString()
    }

    fun children(resolver: ContentResolver, value: String): String {
        val uri = Uri.parse(value)
        val id = if (uri.pathSegments.size > 2)
            DocumentsContract.getDocumentId(uri) else DocumentsContract.getTreeDocumentId(uri)
        val children = DocumentsContract.buildChildDocumentsUriUsingTree(uri, id)
        val columns = arrayOf(Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME,
            Document.COLUMN_MIME_TYPE, Document.COLUMN_SIZE, Document.COLUMN_LAST_MODIFIED)
        val result = JSONArray()
        checkNotNull(resolver.query(children, columns, null, null, null)) { "The folder is unavailable." }.use { c ->
            check(!c.extras.getBoolean(DocumentsContract.EXTRA_LOADING, false)) { "The storage provider is still loading this folder. Scan it again." }
            while (c.moveToNext()) {
                val child = DocumentsContract.buildDocumentUriUsingTree(uri, c.getString(0))
                result.put(JSONObject().put("uri", child.toString()).put("name", c.getString(1))
                    .put("directory", c.getString(2) == Document.MIME_TYPE_DIR)
                    .put("size", c.getLong(3).coerceAtLeast(0)).put("mtime", c.getLong(4)))
            }
        }
        return result.toString()
    }
}
