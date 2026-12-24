package io.github.artcraftandroid.procraft.ui

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** Brushes read from a file join the library only while nothing there is held by its place, which they move. */
class LibraryHoldsPlaceTest {
    @Test
    fun aMenuANameAndADragHoldTheirPlaceAsAQuestionDoes() {
        assertFalse(libraryHoldsPlace(question = false, menu = false, renaming = false, dragging = false))
        assertTrue(libraryHoldsPlace(question = true, menu = false, renaming = false, dragging = false))
        assertTrue(libraryHoldsPlace(question = false, menu = true, renaming = false, dragging = false))
        assertTrue(libraryHoldsPlace(question = false, menu = false, renaming = true, dragging = false))
        assertTrue(libraryHoldsPlace(question = false, menu = false, renaming = false, dragging = true))
    }

    @Test
    fun theLibraryTellsWhatItHoldsAndLetsGoAsItCloses() {
        val main = "src/main/java/io/github/artcraftandroid/procraft"
        val library = File("$main/ui/BrushLibrary.kt").readText()
        val held = library.substringAfter("val held = libraryHoldsPlace(").substringBefore("LaunchedEffect(held)")
        for (what in listOf("deleting", "resetting", "brushMenu", "setMenu", "vm.renamingBrush", "vm.renamingSet", "dragged", "draggedSet")) {
            assertTrue("$what in $held", "$what != null" in held)
        }
        assertTrue("LaunchedEffect(held) { vm.brushQuestionOpen = held }" in library)
        // closed with one still held, what waits comes in
        assertEquals(1, Regex("vm\\.brushQuestionOpen = false").findAll(library).count())
        val joins = File("$main/canvas/CanvasViewModel.kt").readText().substringAfter("fun addBrushesRead()").substringBefore("s.addBrushesRead(")
        assertTrue(joins, "if (studioOpen || brushQuestionOpen || brushesRead.isEmpty()) return" in joins)
    }
}
