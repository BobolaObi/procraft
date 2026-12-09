package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.core.TextAlignment
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Actions › Add's first card: what each row asks the phone for, where the camera writes, and the text it adds. */
class PocketActionsAddTest {
    @Test
    fun eachRowAsksForItsOwnPickerOrTheCamera() {
        assertEquals(listOf("Insert a file", "Insert a photo", "Take a photo", "Add text"), ADD_ROWS.map { it.first })
        assertEquals(AddAsk.Document, addAsk("Insert a file"))
        // the round button in the header goes by the same name: the photo picker too
        assertEquals(AddAsk.Photos, addAsk("Insert a photo"))
        assertEquals(AddAsk.Camera, addAsk("Take a photo"))
        assertEquals(AddAsk.Text, addAsk("Add text"))
        assertEquals("each its own", ADD_ROWS.size, ADD_ROWS.map { it.second }.toSet().size)
        assertNull(addAsk("Paste"))
        // the document picker offers pictures
        assertEquals(listOf("image/*"), ADD_FILE_TYPES)
    }

    @Test
    fun theCameraWritesOneFileTheProviderCanHandOver() {
        val cache = File("cache")
        val photo = cameraFile(cache)
        assertEquals("shared/camera/photo.jpg", photo.relativeTo(cache).invariantSeparatorsPath)
        // the same file each time: a new photo writes over the last
        assertEquals(photo, cameraFile(cache))
        // within the folder the manifest's provider hands over
        val paths = File("src/main/res/xml/pocket_share_paths.xml").readText()
        assertTrue(paths, paths.contains("<cache-path") && paths.contains("path=\"shared/\""))
        val manifest = File("src/main/AndroidManifest.xml").readText()
        assertTrue("the provider's authority", manifest.contains("\${applicationId}.pocketshare"))
    }

    @Test
    fun aGifIsKnownByItsTypeOrName() {
        assertTrue(isGif("image/gif", null))
        assertTrue(isGif(null, "dance.GIF"))
        assertFalse(isGif("image/png", "photo.png"))
        assertFalse(isGif(null, null))
        // read smaller than a new artwork's picture: it is fitted to the canvas
        assertTrue(INSERT_MOST_SIDE in 1..PICTURE_MOST_SIDE)
    }

    @Test
    fun newTextIsAMediumSansInTheColourInUse() {
        val faces = listOf(Triple("Regular", 400, false), Triple("Medium Italic", 500, true), Triple("Medium", 500, false), Triple("Bold", 700, false))
        assertEquals("Medium", mediumStyle(faces))
        // the upright one nearest 500, or any when none is upright
        assertEquals("Bold", mediumStyle(listOf(Triple("Black", 900, false), Triple("Bold", 700, false))))
        assertEquals("Italic", mediumStyle(listOf(Triple("Italic", 400, true))))
        assertEquals("Medium", mediumStyle(emptyList()))
        val t = newTextInfo(listOf(1f, 0.5f, 0.25f), "Medium")
        assertEquals("Text", t.text)
        assertEquals("sans-serif", t.font)
        assertEquals("Medium", t.style)
        assertEquals(TextAlignment.CENTER, t.align)
        assertEquals(listOf(1f, 0.5f, 0.25f), listOf(t.r, t.g, t.b))
        assertEquals(1f, t.opacity, 0f)
        // sized by the core for the screen
        assertEquals(0f, t.size, 0f)
        assertEquals(listOf(0f, 0f, 0f), newTextInfo(emptyList(), "Medium").let { listOf(it.r, it.g, it.b) })
    }
}
