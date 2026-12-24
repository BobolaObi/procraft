package io.github.artcraftandroid.procraft.canvas

import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * #651: Copy & Paste, Feather and Save & Load can be tapped while a freehand path is still open, and did nothing:
 * the path is closed before any of them looks at the selection.
 */
class OpenPathClosesTest {
    private val model = File("src/main/java/io/github/artcraftandroid/procraft/canvas/CanvasViewModel.kt").readText()

    private fun body(of: String) = model.substringAfter(of).substringBefore("\n    }\n")

    @Test
    fun anOpenPathIsClosedBeforeTheSelectionIsUsed() {
        val copy = body("fun copySelectionToLayer()")
        assertTrue(copy, "closeFreehand()" in copy.substringBefore("s.copySelectionToLayer()"))
        val opens = body("fun openSelectionPopup(")
        assertTrue(opens, "closeFreehand()" in opens.substringBefore("selectionPopup ="))
    }
}
