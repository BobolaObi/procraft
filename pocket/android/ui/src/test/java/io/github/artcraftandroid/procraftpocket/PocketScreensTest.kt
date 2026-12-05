package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.core.GalleryArtwork
import io.github.artcraftandroid.procraft.core.GalleryEntry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PocketScreensTest {
    private fun artwork(dir: String, name: String = dir, width: UInt = 1080u, height: UInt = 2340u, modified: Long = 1L) =
        GalleryArtwork(dir, name, width, height, modified, 0u)

    @Test
    fun backGoesFromTheCanvasToTheGalleryAndFromTheGalleryOut() {
        assertEquals(PocketScreen.Gallery, backFrom(PocketScreen.Canvas("/a")))
        assertNull(backFrom(PocketScreen.Gallery))
    }

    @Test
    fun theGalleryListsArtworksInOrderWithAStacksInItsPlace() {
        val entries = listOf(
            GalleryEntry.Artwork(artwork("/g/1", "One")),
            GalleryEntry.Stack("/g/s", "Stack", listOf(artwork("/g/s/2"), artwork("/g/s/3"))),
            GalleryEntry.Artwork(artwork("/g/4", width = 3000u, height = 2000u, modified = 7L)),
        )
        val items = galleryItems(entries)
        assertEquals(listOf("/g/1", "/g/s/2", "/g/s/3", "/g/4"), items.map { it.dir })
        assertEquals(GalleryItem("/g/4", "/g/4", 3000, 2000, 7L), items[3])
        assertEquals("One", items[0].name)
        assertEquals("/g/1/thumbnail.png", items[0].thumbnail.path.replace('\\', '/'))
    }

    @Test
    fun anEmptyGalleryListsNothing() {
        assertEquals(emptyList<GalleryItem>(), galleryItems(emptyList()))
    }

    @Test
    fun aNewCanvasIsTheScreenUprightInEitherTurn() {
        assertEquals(1080 to 2340, screenCanvas(1080, 2340))
        assertEquals(1080 to 2340, screenCanvas(2340, 1080))
        assertEquals(1 to 1, screenCanvas(0, -5))
    }
}
