package io.github.artcraftandroid.procraft.canvas

import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class BackInGalleryTest {
    /**
     * The gallery lists the artwork just left at once, not once its canvas is let go and its time-lapse made a video: those
     * took 0.9 s on a tablet (#539's video: the gallery showed, the artwork's cell came most of a second later).
     */
    @Test
    fun theArtworkJustSavedIsListedBeforeItsCanvasIsLetGo() = runBlocking {
        val tidying = 900L
        val listing = 30L
        val start = System.nanoTime()
        var listedAt = -1L
        var tidiedAt = -1L
        backInGallery(saved = true, list = { delay(listing); listedAt = (System.nanoTime() - start) / 1_000_000 }, tidy = {
            delay(tidying)
            tidiedAt = (System.nanoTime() - start) / 1_000_000
        })
        println("listed after $listedAt ms (before: after the canvas was let go, $tidiedAt ms)")
        assertTrue("listed after $listedAt ms", listedAt in listing until 300L)
        assertTrue("let go after $tidiedAt ms", tidiedAt >= tidying)
        // returns once both are done
        assertTrue(listedAt <= tidiedAt)
    }

    @Test
    fun anArtworkLeftUnsavedListsNothingNew() = runBlocking {
        var listed = 0
        var tidied = 0
        backInGallery(saved = false, list = { listed++ }, tidy = { tidied++ })
        assertEquals(0 to 1, listed to tidied)
    }
}
