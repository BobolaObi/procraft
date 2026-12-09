package io.github.artcraftandroid.procraftpocket

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The gallery's Import, Share and Delete, as the phone names and lays them out. */
class PocketGalleryIoTest {
    @Test
    fun sharedFilesAreNamedAsThePhoneNamesThem() {
        // the artwork's name with spaces as underscores: "Untitled Artwork" goes as Untitled_Artwork
        assertEquals("Untitled_Artwork", sharedArtworkName("Untitled Artwork"))
        assertEquals("Untitled_Artwork", sharedArtworkName("  "))
        assertEquals("Sky_at_dusk", sharedArtworkName("Sky at dusk/"))
        assertEquals(listOf("ProCraft", "PSD", "PDF", "JPEG", "PNG", "TIFF"), GALLERY_SHARE_FORMATS)
        assertEquals(listOf("procraft", "psd", "pdf", "jpg", "png", "tiff"), GALLERY_SHARE_FORMATS.map(::shareExtension))
        // two artworks of one name don't overwrite each other
        val first = freeName("Untitled_Artwork", "png", emptySet())
        assertEquals("Untitled_Artwork.png", first)
        assertEquals("Untitled_Artwork-2.png", freeName("Untitled_Artwork", "png", setOf(first)))
    }

    @Test
    fun picturesAndPackagesAreToldApart() {
        assertTrue(isPictureFile("photo.JPG", null))
        assertTrue(isPictureFile(null, "image/png"))
        assertFalse(isPictureFile("art.procraft", "application/zip"))
        assertFalse(isPictureFile(null, null))
    }

    @Test
    fun layeredPsdsAreToldApartFromPictures() {
        val psd = "8BPS".toByteArray(Charsets.ISO_8859_1)
        // by its first bytes, even when its type says picture
        assertEquals(ImportKind.Psd, importKind("art.psd", "image/vnd.adobe.photoshop", psd))
        assertEquals(ImportKind.Psd, importKind(null, null, psd + byteArrayOf(0, 1)))
        // by its name only when the bytes couldn't be read
        assertEquals(ImportKind.Psd, importKind("big.PSB", null, null))
        assertEquals(ImportKind.Package, importKind("not.psd", null, byteArrayOf(80, 75, 3, 4)))
        assertEquals(ImportKind.Picture, importKind("photo.png", "image/png", byteArrayOf(-119, 80, 78, 71)))
        assertEquals(ImportKind.Package, importKind("art.procraft", "application/zip", byteArrayOf(80, 75, 3, 4)))
        assertEquals(ImportKind.Package, importKind(null, null, byteArrayOf(56, 66)))
    }

    @Test
    fun theDeleteAlertIsTheMeasuredOne() {
        // two stacked capsules 288 × 49 at x 51, y 434 and 494, as for a palette
        val m = MenuSize
        assertEquals(51f, ((390 - m.AlertWidth.value) / 2 + (m.AlertWidth.value - m.AlertButtonWidth.value) / 2), 0.5f)
        assertEquals(434f, (844 - m.AlertHeight.value) / 2 + m.AlertButtonsTop.value, 0.75f)
        assertEquals(494f, (844 - m.AlertHeight.value) / 2 + m.AlertButtonsTop.value + m.AlertButtonPitch.value, 0.75f)
    }
}
