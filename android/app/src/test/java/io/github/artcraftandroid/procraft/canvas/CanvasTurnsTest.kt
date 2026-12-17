package io.github.artcraftandroid.procraft.canvas

import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.thread
import kotlin.concurrent.withLock
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * A brush chosen or the studio opened while something holds the canvas (an autosave held it ten
 * seconds on a tablet): the app's thread goes on at once, and what was asked is done in order once
 * the canvas is free.
 */
class CanvasTurnsTest {
    private val app = Executors.newSingleThreadExecutor { Thread(it, "app") }
    private val scope = CoroutineScope(SupervisorJob() + app.asCoroutineDispatcher())
    private val turns = CanvasTurns(scope)
    private val canvas = ReentrantLock()
    private val done = mutableListOf<String>()

    @After
    fun end() {
        scope.cancel()
        app.shutdownNow()
    }

    private fun free() = canvas.tryLock(20, TimeUnit.MILLISECONDS).also { if (it) canvas.unlock() }

    private fun take(name: String, also: () -> Unit = {}) = turns.take(::free, { canvas.withLock { } }) {
        done += name
        also()
    }

    /** [f] on the app's thread: how long it took there (ms). */
    private fun onApp(f: () -> Unit): Long = app.submit<Long> {
        val began = System.nanoTime()
        f()
        (System.nanoTime() - began) / 1_000_000
    }.get(5, TimeUnit.SECONDS)

    private fun doneBy(count: Int): List<String> {
        val until = System.nanoTime() + 5_000_000_000
        while (System.nanoTime() < until) {
            val now = app.submit<List<String>> { done.toList() }.get()
            if (now.size >= count) return now
            Thread.sleep(5)
        }
        return app.submit<List<String>> { done.toList() }.get()
    }

    @Test
    fun withTheCanvasFreeItIsDoneAtOnce() {
        onApp {
            take("choose")
            assertEquals(listOf("choose"), done)
        }
    }

    @Test
    fun withTheCanvasHeldTheAppGoesOnAndEachIsDoneInOrderOnceItIsFree() {
        val held = CountDownLatch(1)
        val holder = thread {
            canvas.withLock {
                held.countDown()
                Thread.sleep(600)
            }
        }
        held.await()
        val took = onApp {
            take("choose")
            take("open") { take("within") }
            take("name")
        }
        assertTrue("the app's thread was held up $took ms", took < 300)
        assertEquals("nothing is done while it is held", emptyList<String>(), app.submit<List<String>> { done.toList() }.get())
        holder.join()
        val order = doneBy(4)
        assertEquals(listOf("choose", "open", "name", "within"), order)
        // free again: done at once, as ever
        onApp {
            take("after")
            assertEquals("after", done.last())
        }
    }
}
