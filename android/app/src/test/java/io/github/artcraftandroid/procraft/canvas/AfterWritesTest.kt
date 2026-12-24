package io.github.artcraftandroid.procraft.canvas

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/** Brushes just brought in are in the library of the next artwork, opened while they are still being kept. */
class AfterWritesTest {
    @Test
    fun theLibraryIsReadOnceTheWriteBeforeItHasEnded() = runBlocking<Unit> {
        val writes = Mutex()
        val begun = CompletableDeferred<Unit>()
        val go = CompletableDeferred<Unit>()
        var kept = listOf("Inks")
        launch {
            writes.withLock {
                begun.complete(Unit)
                go.await()
                kept = listOf("Brought in", "Inks")
            }
        }
        begun.await()
        val read = async { afterWrites(writes) { kept } }
        delay(50)
        assertFalse(read.isCompleted)
        go.complete(Unit)
        assertEquals(listOf("Brought in", "Inks"), read.await())
    }
}
