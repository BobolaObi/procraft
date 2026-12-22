package io.github.artcraftandroid.procraft.canvas

import android.app.Application
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Which way up a picture brought in stands: a camera's photo says how it is to be turned. */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class)
class UprightTest {
    /** A JPEG's beginning with [orientation] noted as a camera notes it. */
    private fun jpeg(orientation: Int): ByteArray {
        val exif = "Exif".toByteArray() + byteArrayOf(0, 0) + "MM".toByteArray() +
            byteArrayOf(0, 0x2a, 0, 0, 0, 8, 0, 1, 1, 0x12, 0, 3, 0, 0, 0, 1, 0, orientation.toByte(), 0, 0, 0, 0, 0, 0)
        val soi = byteArrayOf(0xff.toByte(), 0xd8.toByte())
        val end = byteArrayOf(0xff.toByte(), 0xd9.toByte())
        return soi + byteArrayOf(0xff.toByte(), 0xe1.toByte(), 0, (exif.size + 2).toByte()) + exif + end
    }

    @Test
    fun `a photo's turn is read from its file, none where it says none`() {
        for (orientation in 1..8) assertEquals(orientation, pictureTurn { jpeg(orientation).inputStream() })
        assertEquals(1, pictureTurn { jpeg(0).inputStream() })
        assertEquals(1, pictureTurn { jpeg(9).inputStream() })
        assertEquals(1, pictureTurn { "not a picture".byteInputStream() })
        assertEquals(1, pictureTurn { null })
        assertEquals(1, pictureTurn { error("gone") })
    }

    /** Where the way across and the way down of the pixels as kept point once upright, by EXIF's table. */
    @Test
    fun `each of the eight ways turns the pixels as EXIF says`() {
        val ways = mapOf(
            1 to floatArrayOf(1f, 0f, 0f, 1f), 2 to floatArrayOf(-1f, 0f, 0f, 1f), 3 to floatArrayOf(-1f, 0f, 0f, -1f),
            4 to floatArrayOf(1f, 0f, 0f, -1f), 5 to floatArrayOf(0f, 1f, 1f, 0f), 6 to floatArrayOf(0f, 1f, -1f, 0f),
            7 to floatArrayOf(0f, -1f, -1f, 0f), 8 to floatArrayOf(0f, -1f, 1f, 0f),
        )
        for ((orientation, way) in ways) {
            val at = floatArrayOf(1f, 0f, 0f, 1f)
            turned(orientation).mapVectors(at)
            assertArrayEquals("$orientation", way, at, 1e-5f)
        }
    }
}
