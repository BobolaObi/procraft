package io.github.artcraftandroid.procraftpocket

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ColorSpace
import android.net.Uri
import android.provider.OpenableColumns
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.PsdOutcome
import io.github.artcraftandroid.procraft.core.ThumbnailImage
import io.github.artcraftandroid.procraft.core.importPsd
import java.io.File
import java.nio.ByteBuffer
import java.util.zip.ZipFile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The formats the gallery shares an artwork as, in the order Actions › Share lists them. */
val GALLERY_SHARE_FORMATS = listOf("ProCraft", "PSD", "PDF", "JPEG", "PNG", "TIFF")

/** A shared file's extension for [format]. */
fun shareExtension(format: String): String = when (format) {
    "ProCraft" -> "procraft"
    "PSD" -> "psd"
    "PDF" -> "pdf"
    "JPEG" -> "jpg"
    "PNG" -> "png"
    else -> "tiff"
}

/** A shared artwork's file name: its name with spaces as underscores (as the phone names them), plain letters only. */
fun sharedArtworkName(name: String): String =
    name.trim().ifEmpty { "Untitled Artwork" }.replace(' ', '_').filter { it.isLetterOrDigit() || it in "_-" }.ifEmpty { "Untitled_Artwork" }

/** [base].[extension] in [taken]'s company: a number added when the name is already used. */
fun freeName(base: String, extension: String, taken: Set<String>): String {
    var name = "$base.$extension"
    var n = 2
    while (name in taken) name = "$base-${n++}.$extension"
    return name
}

/** Whether a file called [name] is a picture (made into an artwork of one layer) rather than a layered package. */
fun isPictureFile(name: String?, mime: String?): Boolean =
    mime?.startsWith("image/") == true || name?.substringAfterLast('.', "")?.lowercase() in PICTURE_EXTENSIONS

/** What an imported file is read as. */
enum class ImportKind { Psd, Picture, Package }

/**
 * What the file called [name] ([mime] its type, [head] its first bytes) is read as: a layered PSD
 * (or PSB) by its first bytes, or its name where they couldn't be read, before a picture (a PSD's
 * type is a picture's too); else a picture by its type or name; else a package.
 */
fun importKind(name: String?, mime: String?, head: ByteArray?): ImportKind = when {
    head != null && head.size >= 4 && String(head, 0, 4, Charsets.ISO_8859_1) == "8BPS" -> ImportKind.Psd
    head == null && name?.substringAfterLast('.', "")?.lowercase() in PSD_EXTENSIONS -> ImportKind.Psd
    isPictureFile(name, mime) -> ImportKind.Picture
    else -> ImportKind.Package
}

private val PSD_EXTENSIONS = setOf("psd", "psb")

/** The first [count] bytes of the file at [uri]; null if it can't be read. */
fun readHead(context: Context, uri: Uri, count: Int = 4): ByteArray? = runCatching {
    context.contentResolver.openInputStream(uri)?.use { input ->
        val out = ByteArray(count)
        var got = 0
        while (got < count) {
            val n = input.read(out, got, count - got)
            if (n < 0) break
            got += n
        }
        out.copyOf(got)
    }
}.getOrNull()

/** The layered PSD [source] made into the artwork folder [dir], named [title]; false if it couldn't be. */
fun importPsdFile(source: File, dir: String, title: String): Boolean =
    runCatching { importPsd(source.path, dir, title) == PsdOutcome.Imported }.getOrDefault(false)

private val PICTURE_EXTENSIONS = setOf("png", "jpg", "jpeg", "webp", "gif", "bmp", "heic", "heif")

/** The longest side a picture is read at (a larger one is read smaller). */
const val PICTURE_MOST_SIDE = 8192

/** Artwork [dir] written as [format] at [out]: false if it couldn't be. */
fun writeArtwork(dir: String, format: String, out: File): Boolean = runCatching {
    CanvasSession.open(dir).use { s ->
        s.resetExportProgress()
        if (!s.prepareOffscreen()) return@use false
        when (format) {
            "ProCraft" -> s.exportPackage(out.path, System.nanoTime().toULong(), null)
            "PSD" -> s.exportPsd(out.path)
            "PDF" -> s.exportPdf(out.path, false, 100u)
            "JPEG" -> s.exportJpeg(out.path)
            "PNG" -> s.exportPng(out.path)
            else -> s.exportTiff(out.path)
        }
        out.length() > 0
    }
}.getOrDefault(false)

/** The longest side a picture brought onto the canvas is read at, as the tablet reads one (it is fitted to the canvas). */
const val INSERT_MOST_SIDE = 4096

/** Whether a file of MIME [type] called [name] is a GIF (a moving one's frames come in as frames). */
fun isGif(type: String?, name: String?): Boolean =
    type.equals("image/gif", ignoreCase = true) || name?.trim()?.endsWith(".gif", ignoreCase = true) == true

/**
 * The picture at [uri] in sRGB, for the core: [premultiplied] to make an artwork of, straight to
 * bring onto a canvas; read at most [most] pixels on its longest side. Null if it can't be read.
 */
fun readPicture(context: Context, uri: Uri, premultiplied: Boolean = true, most: Int = PICTURE_MOST_SIDE): ThumbnailImage? = runCatching {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    context.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
    var sample = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / sample > most) sample *= 2
    val options = BitmapFactory.Options().apply {
        inSampleSize = sample
        inPremultiplied = premultiplied
        inPreferredConfig = Bitmap.Config.ARGB_8888
        inPreferredColorSpace = ColorSpace.get(ColorSpace.Named.SRGB)
    }
    val bitmap = context.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, options) } ?: return@runCatching null
    try {
        val bytes = ByteBuffer.allocate(bitmap.byteCount)
        bitmap.copyPixelsToBuffer(bytes)
        ThumbnailImage(bitmap.width.toUInt(), bitmap.height.toUInt(), bytes.array())
    } finally {
        bitmap.recycle()
    }
}.getOrNull()

/** The name the file at [uri] goes by, if its provider says. */
fun providedName(context: Context, uri: Uri): String? = runCatching {
    context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
}.getOrNull()

/** The file at [uri] copied into the cache, to be read as a package; null if it couldn't be. */
fun copyIn(context: Context, uri: Uri): File? {
    val temp = File(context.cacheDir, "import-${System.nanoTime()}")
    return runCatching {
        context.contentResolver.openInputStream(uri)?.use { input -> temp.outputStream().use { input.copyTo(it) } } ?: error("nothing to read")
        temp
    }.getOrElse {
        temp.delete()
        null
    }
}

/** The layered package [source] made into the artwork folder [dir], its preview as the thumbnail until opened; false if it isn't one. */
fun importPackage(source: File, dir: String): Boolean = runCatching {
    CanvasSession.openPackage(source.path).use {
        it.prepareOffscreen()
        it.save(dir)
    }
    runCatching {
        ZipFile(source).use { zip ->
            zip.getEntry("QuickLook/Thumbnail.png")?.let { e ->
                zip.getInputStream(e).use { input -> File(dir, "thumbnail.png").outputStream().use { input.copyTo(it) } }
            }
        }
    }
    true
}.getOrDefault(false)

/** Preview: the picked artworks one at a time, filling the screen; a swipe goes to the next, a tap closes. */
@Composable
fun GalleryPreview(items: List<GalleryItem>, close: () -> Unit) {
    val pages = rememberPagerState { items.size }
    Box(Modifier.fillMaxSize().background(LocalPocketColors.current.gallery).pointerInput(Unit) { detectTapGestures { close() } }) {
        HorizontalPager(pages, Modifier.fillMaxSize()) { i ->
            val item = items[i]
            val picture by produceState<ImageBitmap?>(null, item.dir) {
                value = withContext(Dispatchers.IO) { runCatching { BitmapFactory.decodeFile(item.thumbnail.path)?.asImageBitmap() }.getOrNull() }
            }
            Box(Modifier.fillMaxSize().padding(16.dp), contentAlignment = Alignment.Center) {
                picture?.let { Image(it, item.name, Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
            }
        }
    }
}
