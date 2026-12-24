package io.github.artcraftandroid.procraft.canvas

import io.github.artcraftandroid.procraft.core.BrushInfo
import io.github.artcraftandroid.procraft.core.BrushSetInfo
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** A change to the library that waited for the canvas (a big artwork being saved) falls on what it was asked for, or on nothing. */
class SamePlaceTest {
    private fun library(vararg sets: Pair<String, List<String>>, chosen: UInt? = null) = sets.mapIndexed { s, (name, brushes) ->
        BrushSetInfo(name, brushes.mapIndexed { i, b -> BrushInfo(s.toUInt(), i.toUInt(), b) }, 0u, chosen)
    }

    private val before = library("Inks" to listOf("Fine", "Broad", "Broad"), "Chalks" to listOf("Soft", "Hard"), "Mine" to listOf("Best"))

    @Test
    fun aBrushDeletedTwiceTakesOnlyItself() {
        assertTrue(samePlaceStill(before, before, 1, 0))
        val after = library("Inks" to listOf("Fine", "Broad", "Broad"), "Chalks" to listOf("Hard"), "Mine" to listOf("Best"))
        assertFalse(samePlaceStill(before, after, 1, 0))
        // nor the next of the same name
        val twin = library("Inks" to listOf("Fine", "Broad"), "Chalks" to listOf("Soft", "Hard"), "Mine" to listOf("Best"))
        assertFalse(samePlaceStill(before, twin, 0, 1))
    }

    @Test
    fun aSetDeletedTwiceTakesOnlyItself() {
        assertTrue(samePlaceStill(before, before, 1))
        val after = library("Inks" to listOf("Fine", "Broad", "Broad"), "Mine" to listOf("Best"))
        assertFalse(samePlaceStill(before, after, 1))
        // the last one gone: nothing there
        assertFalse(samePlaceStill(before, after, 2))
    }

    @Test
    fun aChangeElsewhereLeavesTheOneAskedForInItsPlace() {
        val renamed = library("Pens" to listOf("Fine", "Broad", "Broad"), "Chalks" to listOf("Soft", "Hard"), "Mine" to listOf("Best"), chosen = 0u)
        assertTrue(samePlaceStill(before, renamed, 1))
        assertTrue(samePlaceStill(before, renamed, 1, 1))
    }

    @Test
    fun aLibraryDeletedTwiceTakesOnlyItself() {
        val libraries = listOf("Brushes", "Old", "Mine")
        assertTrue(sameLibraryStill(libraries, libraries, 1))
        assertFalse(sameLibraryStill(libraries, listOf("Brushes", "Mine"), 1))
        assertFalse(sameLibraryStill(libraries, libraries, 3))
    }
}
