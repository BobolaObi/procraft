package io.github.artcraftandroid.procraftpocket

import kotlinx.coroutines.CompletableDeferred
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** Leaving the canvas closes its session only once the view standing now has let the window go. */
class PocketWindowHeldTest {
    @Test
    fun aViewMadeAgainIsWaitedForToo() {
        // the artwork opened, its first view made: what leaving waits for stays the same
        val opened = CompletableDeferred<Unit>()
        assertSame(opened, heldAgain(opened))
        // the activity made again: that view lets the window go, and another takes it
        opened.complete(Unit)
        val again = heldAgain(opened)
        assertNotSame(opened, again)
        assertFalse("leaving waits for the view made again", again.isCompleted)
        again.complete(Unit)
        assertTrue(again.isCompleted)
    }
}
