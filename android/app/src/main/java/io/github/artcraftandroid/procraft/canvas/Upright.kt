package io.github.artcraftandroid.procraft.canvas

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import io.github.artcraftandroid.procraft.core.ThumbnailImage
import io.github.artcraftandroid.procraft.core.pictureOnItsSide
import io.github.artcraftandroid.procraft.core.pictureUpright
import java.io.ByteArrayInputStream
import java.io.InputStream
import java.nio.ByteBuffer

/**
 * How the picture [open] gives is to be turned to stand upright, as its file says (EXIF's orientation,
 * 1 to 8; 1, as it is, where it says nothing). BitmapFactory gives a picture's pixels as its file keeps
 * them, never turned, HEIC and WebP too: a camera keeps most photos on their side.
 */
internal fun pictureTurn(open: () -> InputStream?): Int = runCatching {
    open()?.use { ExifInterface(it).getAttributeInt(ExifInterface.TAG_ORIENTATION, 1) }
}.getOrNull()?.takeIf { it in 1..8 } ?: 1

/** What turns a picture kept the way EXIF's orientation [orientation] says (1 to 8) upright. */
internal fun turned(orientation: Int) = Matrix().apply {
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

/** This picture (premultiplied, as one to draw is) turned upright as [turn] says; it is let go if another is made of it. */
internal fun Bitmap.upright(turn: Int): Bitmap {
    if (turn !in 2..8) return this
    val made = Bitmap.createBitmap(this, 0, 0, width, height, turned(turn), false)
    if (made !== this) recycle()
    return made
}

/** The picture [open] gives, whole and upright, to be drawn; null if it can't be read. */
internal fun uprightPicture(open: () -> InputStream?): Bitmap? = runCatching {
    open()?.use { BitmapFactory.decodeStream(it) }?.upright(pictureTurn(open))
}.getOrNull()

/** The picture in [bytes], whole and upright, to be drawn; null if it can't be read. */
internal fun uprightPicture(bytes: ByteArray): Bitmap? = uprightPicture { ByteArrayInputStream(bytes) }

/** [bitmap]'s pixels as they are, for the core, turned upright as [turn] says. */
internal fun uprightPixels(bitmap: Bitmap, turn: Int): ThumbnailImage {
    val bytes = ByteBuffer.allocate(bitmap.width * bitmap.height * 4)
    bitmap.copyPixelsToBuffer(bytes)
    val image = ThumbnailImage(bitmap.width.toUInt(), bitmap.height.toUInt(), bytes.array())
    return if (turn == 1) image else pictureUpright(image, turn.toUByte())
}

/** A picture [width] by [height] as its file keeps it, its size upright as [turn] says. */
internal fun uprightSize(width: Int, height: Int, turn: Int): Pair<Int, Int> = if (pictureOnItsSide(turn.toUByte())) height to width else width to height
