package io.github.artcraftandroid.procraft.canvas

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.net.Uri
import io.github.artcraftandroid.procraft.AppLog
import io.github.artcraftandroid.procraft.core.PickedFile
import io.github.artcraftandroid.procraft.core.Plugins
import java.io.File
import java.io.InputStream
import java.io.OutputStream

/**
 * Hands plugins the files picked for them and saves theirs where the person chose, for both interfaces:
 * each streamed through a file of the app's cache, never held whole, a big photo made smaller as it is
 * read where the plugin asked for that. Not from the main thread.
 */
class PluginFileHands(private val app: Context, private val plugins: Plugins) {
    /** [ask] answered with what was picked at [uris] (none: cancelled). */
    fun answer(ask: PluginFileAsk, uris: List<Uri>) {
        when (ask) {
            is PluginFileAsk.Save -> {
                val saved = uris.firstOrNull()?.let { save(File(ask.path), it) } == true
                runCatching { plugins.fileSaved(ask.plugin, ask.request, saved) }.onFailure { AppLog.e(TAG, "telling a plugin its file was saved", it) }
            }
            is PluginFileAsk.Pick -> {
                val dir = File(app.cacheDir, "plugin-picks/${ask.request}-${System.nanoTime()}").apply { mkdirs() }
                try {
                    val most = ask.pick.mostSide?.toInt()
                    val files = uris.mapIndexedNotNull { i, uri -> handed(uri, File(dir, "$i"), most) }
                    plugins.filesPicked(ask.plugin, ask.request, files)
                } catch (e: Exception) {
                    AppLog.e(TAG, "handing picked files to a plugin", e)
                } finally {
                    dir.deleteRecursively()
                }
            }
        }
    }

    /** The pictures on the clipboard (files.pick from the clipboard); none if it holds none. */
    fun clipboardPictures(): List<Uri> {
        val clip = runCatching { app.getSystemService(android.content.ClipboardManager::class.java)?.primaryClip }.getOrNull() ?: return emptyList()
        val uris = (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
        return uris.filter { uri -> runCatching { app.contentResolver.getType(uri) }.getOrNull()?.startsWith("image/") != false }
    }

    /** What is at [uri] in the cache file [to], a picture at most [most] pixels on its longer side; null if it can't be read. */
    private fun handed(uri: Uri, to: File, most: Int?): PickedFile? {
        val open = { app.contentResolver.openInputStream(uri) }
        val size = most?.let { side -> runCatching { madeSmaller(side, open, to) }.onFailure { AppLog.e(TAG, "making a picked picture smaller", it) }.getOrNull() }
        val there = size != null || runCatching { open()?.use { input -> to.outputStream().use { copyUpTo(input, it) } } }
            .onFailure { AppLog.e(TAG, "reading a file picked for a plugin", it) }.getOrNull() == true
        if (!there) {
            AppLog.w(TAG, "a file picked for a plugin wasn't handed to it: unreadable or over ${MOST_BYTES shr 20} MB")
            return null
        }
        return PickedFile(PluginFilePicks.shownName(shownName(uri)), to.path, (size?.first ?: 0).toUInt(), (size?.second ?: 0).toUInt())
    }

    private fun shownName(uri: Uri): String? = runCatching {
        app.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
    }.getOrNull()

    private fun save(from: File, to: Uri): Boolean = runCatching {
        app.contentResolver.openOutputStream(to, "wt")?.use { out -> from.inputStream().use { it.copyTo(out) } } != null
    }.onFailure { AppLog.e(TAG, "saving a plugin's file", it) }.getOrDefault(false)

    companion object {
        private const val TAG = "ProCraft"

        /** The most bytes of a picked file handed to a plugin (the core's MOST_PICKED_BYTES, plugins/v2.rs). */
        const val MOST_BYTES = 1L shl 30

        /** [input] copied to [out], false if it holds more than [most] bytes. */
        fun copyUpTo(input: InputStream, out: OutputStream, most: Long = MOST_BYTES): Boolean {
            val buffer = ByteArray(64 * 1024)
            var copied = 0L
            while (true) {
                val n = input.read(buffer)
                if (n < 0) return true
                copied += n
                if (copied > most) return false
                out.write(buffer, 0, n)
            }
        }

        /** The kinds of picture the core reads itself; any other is handed over as one of them. */
        private val READ = setOf("image/png", "image/jpeg", "image/webp", "image/gif", "image/bmp", "image/x-ms-bmp")

        /**
         * The picture [open] gives written to [to] with its longer side [most] pixels at most, upright and in
         * sRGB (a JPEG, or a PNG where it is see-through): its size as it was. Null for one no bigger that the
         * core reads as it is, or that isn't a picture.
         */
        internal fun madeSmaller(most: Int, open: () -> InputStream?, to: File): Pair<Int, Int>? {
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            open()?.use { BitmapFactory.decodeStream(it, null, bounds) }
            val (w, h) = bounds.outWidth to bounds.outHeight
            if (w <= 0 || h <= 0) return null
            if (maxOf(w, h) <= most && bounds.outMimeType in READ) return null
            val turn = open()?.use { runCatching { android.media.ExifInterface(it).getAttributeInt(android.media.ExifInterface.TAG_ORIENTATION, 1) }.getOrDefault(1) } ?: 1
            val options = BitmapFactory.Options().apply {
                inSampleSize = pictureSample(w, h, most)
                inPreferredConfig = Bitmap.Config.ARGB_8888
                inPreferredColorSpace = android.graphics.ColorSpace.get(android.graphics.ColorSpace.Named.SRGB)
            }
            val read = open()?.use { BitmapFactory.decodeStream(it, null, options) } ?: return null
            val shrink = minOf(1f, most.toFloat() / maxOf(read.width, read.height))
            val upright = android.graphics.Matrix().apply {
                postScale(shrink, shrink)
                postConcat(turned(turn))
            }
            val made = if (upright.isIdentity) read else Bitmap.createBitmap(read, 0, 0, read.width, read.height, upright, true)
            to.outputStream().use { out ->
                if (made.hasAlpha()) made.compress(Bitmap.CompressFormat.PNG, 100, out) else made.compress(Bitmap.CompressFormat.JPEG, 92, out)
            }
            if (made !== read) read.recycle()
            made.recycle()
            return if (turn >= 5) h to w else w to h
        }

        /** What turns a picture kept the way EXIF's orientation [orientation] says (1 to 8) upright. */
        internal fun turned(orientation: Int) = android.graphics.Matrix().apply {
            when (orientation) {
                2 -> setScale(-1f, 1f)
                3 -> setRotate(180f)
                4 -> setScale(1f, -1f)
                5 -> { setRotate(90f); postScale(-1f, 1f) }
                6 -> setRotate(90f)
                7 -> { setRotate(270f); postScale(-1f, 1f) }
                8 -> setRotate(270f)
            }
        }
    }
}
