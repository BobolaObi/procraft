package io.github.artcraftandroid.procraft.ui

import android.app.Application
import android.graphics.Bitmap
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import java.nio.ByteBuffer

/**
 * Discord: colours picked from the Reference window came out other than the window showed them. On
 * a Display P3 canvas its picture is marked Display P3, and the eyedropper read it through
 * Bitmap.getPixel, which gives sRGB's numbers for the colour: taken as the canvas's own numbers,
 * another colour. Picked by its own numbers, it is the canvas's colour.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ReferenceColourTest {
    @After
    fun plain() = CanvasSpace.set(false)

    /** A 4 x 4 picture of the canvas's [rgb] (premultiplied, [alpha]), marked as the canvas's pictures are. */
    private fun picture(rgb: Int, alpha: Int = 255): Bitmap {
        val bitmap = CanvasSpace.tag(Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888))
        val c = { k: Int -> (((rgb shr k) and 0xFF) * alpha + 127) / 255 }
        val bytes = ByteArray(4 * 4 * 4) { i -> (when (i % 4) { 0 -> c(16); 1 -> c(8); 2 -> c(0); else -> alpha }).toByte() }
        bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(bytes))
        return bitmap
    }

    @Test
    fun aDisplayP3CanvasColourIsPickedFromTheWindowAsItIs() {
        CanvasSpace.set(true)
        val colour = 0x8040C0
        val bitmap = picture(colour)
        assertEquals(android.graphics.ColorSpace.get(android.graphics.ColorSpace.Named.DISPLAY_P3), bitmap.colorSpace)
        // (what getPixel gave: sRGB's numbers for it)
        val srgb = bitmap.getPixel(1, 2) and 0xFFFFFF
        println("Display P3 #%06X: getPixel gives #%06X, picked #%06X".format(colour, srgb, CanvasSpace.pixel(bitmap, 1, 2)))
        assertNotEquals("getPixel gives sRGB's numbers: no test of it", colour, srgb)
        assertEquals(colour, CanvasSpace.pixel(bitmap, 1, 2))
        // an sRGB canvas's alike, and paint half see-through as it is under the alpha
        CanvasSpace.set(false)
        assertEquals(colour, CanvasSpace.pixel(picture(colour), 3, 3))
        val half = CanvasSpace.pixel(picture(0x80C040, 128), 0, 0)
        for (k in listOf(16, 8, 0)) assertTrue("%06X".format(half), kotlin.math.abs(((half shr k) and 0xFF) - ((0x80C040 shr k) and 0xFF)) <= 2)
    }

    @Test
    fun theWindowsEyedropperPicksByTheNumbers() {
        val model = File("src/main/java/io/github/artcraftandroid/procraft/canvas/CanvasViewModel.kt").readText()
        val pick = model.substringAfter("fun pickReference(").substringBefore("picking = PickState(")
        assertTrue(pick.contains("CanvasSpace.pixel(bitmap, x, y)"))
        assertTrue(!pick.contains("getPixel"))
    }
}
