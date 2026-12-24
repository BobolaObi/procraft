package io.github.artcraftandroid.procraft.canvas

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** A video's frames coming in, one after another for minutes, stop with the artwork they go into. */
class TakeFramesTest {
    @Test
    fun framesStopAsTheArtworkIsLeft() {
        var open = true
        val came = mutableListOf<Int>()
        val full = takeFrames(100, { open }) { i ->
            came += i
            if (i == 3) open = false
            true
        }
        assertEquals(listOf(0, 1, 2, 3), came)
        assertFalse(full)
    }

    @Test
    fun framesStopWhereThereIsNoMoreRoomAndPassOverOnesThatCantBeRead() {
        val asked = mutableListOf<Int>()
        assertTrue(takeFrames(10, { true }) { i ->
            asked += i
            if (i == 1) null else i < 4
        })
        assertEquals(listOf(0, 1, 2, 3, 4), asked)
        assertFalse(takeFrames(3, { true }) { true })
    }
}
