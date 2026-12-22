package io.github.artcraftandroid.procraft

import org.junit.Assert.assertEquals
import org.junit.Test

/** The watches kept for the log while an interface shows, the tablet's or the phone's. */
class FrontTest {
    private val said = mutableListOf<String>()
    private val front = Front<String>({ said += "begin $it" }, { said += "end" })

    @Test
    fun `they run while an interface shows, begun once`() {
        front.came("full")
        front.came("full")
        front.went("full")
        front.went("full")
        assertEquals(listOf("begin full", "end"), said)
    }

    @Test
    fun `switched to the other interface they go on for it`() {
        front.came("full")
        front.came("pocket")
        front.went("full")
        assertEquals(listOf("begin full", "end", "begin pocket"), said)
        front.went("pocket")
        assertEquals("end", said.last())
        assertEquals(4, said.size)
    }
}
