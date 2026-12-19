package com.tonearm.player

import android.content.ContentProvider
import android.content.ContentValues
import android.content.Context
import android.database.Cursor
import android.net.Uri
import android.os.Binder
import android.os.ParcelFileDescriptor
import java.io.FileNotFoundException

/** Android Auto reads small covers lazily, without putting bitmaps into browse
 * results or revealing the server URL, file paths or login to the host. */
class CarArtworkProvider : ContentProvider() {
    companion object {
        internal fun uri(context: Context, account: String, id: Long): Uri =
            Uri.Builder().scheme("content").authority(context.packageName + ".car-art")
                .appendPath(account).appendPath(id.toString()).build()
    }

    override fun onCreate() = true
    override fun getType(uri: Uri) = "image/*"

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        val ctx = context ?: throw FileNotFoundException()
        if (mode != "r" || !CarAccess.allowed(ctx, Binder.getCallingUid(), callingPackage))
            throw SecurityException("Only a media host can read covers")
        val parts = uri.pathSegments
        val id = parts.getOrNull(1)?.toLongOrNull() ?: throw FileNotFoundException()
        if (parts.size != 2 || parts[0].length > 64 || id == 0L) throw FileNotFoundException()
        return openPipeHelper(uri, getType(uri), null, id) { output, _, _, _, _ ->
            ParcelFileDescriptor.AutoCloseOutputStream(output).use { stream ->
                // The host can close the pipe when a row scrolls out of view.
                runCatching { AudioBridge.carArtwork(parts[0], id)?.let { stream.write(it) } }
            }
        }
    }

    override fun query(uri: Uri, projection: Array<out String>?, selection: String?,
        selectionArgs: Array<out String>?, sortOrder: String?): Cursor? = null
    override fun insert(uri: Uri, values: ContentValues?): Uri? = null
    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<out String>?) = 0
    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<out String>?) = 0
}
