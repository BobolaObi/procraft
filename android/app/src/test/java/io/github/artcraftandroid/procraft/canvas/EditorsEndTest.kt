package io.github.artcraftandroid.procraft.canvas

import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * An artwork left with the brush studio, Crop & Resize, the guide editor or text open (a file opened from another app)
 * ends them first: they stood over the next artwork, and Cancel in the studio deleted that one's brush in use.
 */
class EditorsEndTest {
    private val model = File("src/main/java/io/github/artcraftandroid/procraft/canvas/CanvasViewModel.kt").readText()

    private fun body(of: String) = model.substringAfter(of).substringBefore("\n    }\n")

    @Test
    fun leavingAnArtworkEndsWhatIsOpenOverItBeforeItIsSaved() {
        val close = body("fun closeArtwork(")
        assertTrue(close, "endEditors()" in close.substringBefore("saveToLeave("))
        val ends = body("private fun endEditors()")
        for (end in listOf("studioClosed(true)", "endCrop(false)", "closeGuideEditor(true)", "textInfo = null", "textStyleOpen = false")) {
            assertTrue("$end in $ends", end in ends)
        }
        // the studio's own end forgets that its brush was new, so a later Cancel deletes nothing
        assertTrue("studioNew = false" in body("private fun studioClosed("))
    }
}
