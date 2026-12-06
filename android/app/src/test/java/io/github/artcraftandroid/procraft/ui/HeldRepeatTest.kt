package io.github.artcraftandroid.procraft.ui

import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Undo or Redo held down: it repeats as the core times it while the button is on, and stops for
 * good as it turns off. Held down to the start of the history, its repeats used to run on unseen,
 * undoing every stroke laid afterwards as soon as it was laid (the brushes seemed not to work).
 */
class HeldRepeatTest {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    @After
    fun end() = scope.cancel()

    @Test
    fun heldDownToTheStartOfTheHistoryItStopsAndNeverUndoesAStrokeLaidAfter() {
        // five steps to undo, and every repeat due at once
        val left = AtomicInteger(5)
        val undone = AtomicInteger()
        val on = { left.get() > 0 }
        val repeat = scope.launch {
            repeatWhileHeld({ 9.0 }, on, { undone.incrementAndGet(); left.decrementAndGet() }, { 1000u }, 2)
        }
        Thread.sleep(150)
        assertEquals("each of the five undone once", 5, undone.get())
        assertTrue("it ended at the start of the history", repeat.isCompleted)
        // a stroke laid now is one step to undo again: nothing takes it away
        left.set(1)
        Thread.sleep(150)
        assertEquals(5, undone.get())
        assertEquals(1, left.get())
    }

    @Test
    fun whileItsButtonIsOnItRepeatsAsOftenAsTheCoreSaysThenWaits() {
        val due = AtomicInteger(3)
        val done = AtomicInteger()
        val repeat = scope.launch {
            repeatWhileHeld({ 1.0 }, { true }, { done.incrementAndGet() }, { due.get().toUInt() }, 2)
        }
        Thread.sleep(100)
        assertEquals(3, done.get())
        // the next one comes due: done once more, and it goes on waiting
        due.set(4)
        Thread.sleep(100)
        assertEquals(4, done.get())
        assertFalse(repeat.isCompleted)
        repeat.cancel()
    }
}
