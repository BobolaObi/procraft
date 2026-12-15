package io.github.artcraftandroid.procraftpocket

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.core.content.FileProvider
import java.io.File

/** The cache folder whose files may be handed to other apps (see the manifest's provider). */
fun shareFolder(context: Context): File = File(context.cacheDir, SHARE_FOLDER).apply { mkdirs() }

/** A fresh folder in [shareFolder] for one share: what an earlier share left is cleared first. */
fun freshShareFolder(context: Context, name: String): File =
    File(shareFolder(context), name).apply {
        deleteRecursively()
        mkdirs()
    }

/** The MIME type a shared file goes as, by its extension. */
fun shareMime(name: String): String = when (name.substringAfterLast('.', "").lowercase()) {
    "png" -> "image/png"
    "jpg", "jpeg" -> "image/jpeg"
    "gif" -> "image/gif"
    "tif", "tiff" -> "image/tiff"
    "psd" -> "image/vnd.adobe.photoshop"
    "pdf" -> "application/pdf"
    "mp4" -> "video/mp4"
    else -> "application/octet-stream"
}

/** The MIME type files called [names] go as: [mime] where their maker says (a plugin's file), else by their extensions, one for all or any. */
fun shareType(names: List<String>, mime: String? = null): String =
    mime?.takeIf { it.isNotBlank() } ?: names.map(::shareMime).distinct().singleOrNull() ?: "*/*"

/** Hands [files] (in [shareFolder]) to the app the user picks, as [mime] if given (else by their extensions). */
fun shareFiles(context: Context, files: List<File>, mime: String? = null) {
    if (files.isEmpty()) return
    val authority = context.packageName + SHARE_AUTHORITY
    val uris = files.map { FileProvider.getUriForFile(context, authority, it) }
    val type = shareType(files.map { it.name }, mime)
    val send = if (uris.size == 1) {
        Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, uris[0])
    } else {
        Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
    }
    send.type = type
    send.clipData = ClipData.newRawUri(files[0].name, uris[0]).apply { uris.drop(1).forEach { addItem(ClipData.Item(it)) } }
    send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    context.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
}

/**
 * Take a photo's picture: the one file the camera app writes, written over each time, in the
 * [cache] folder's share folder (so the manifest's provider can hand it over).
 */
fun cameraFile(cache: File): File = File(File(cache, SHARE_FOLDER), CAMERA_FILE)

/** [cameraFile] as the address the camera app writes to (its folder made first). */
fun cameraUri(context: Context): Uri {
    val file = cameraFile(context.cacheDir).apply { parentFile?.mkdirs() }
    return FileProvider.getUriForFile(context, context.packageName + SHARE_AUTHORITY, file)
}

private const val SHARE_FOLDER = "shared"
private const val SHARE_AUTHORITY = ".pocketshare"
private const val CAMERA_FILE = "camera/photo.jpg"
