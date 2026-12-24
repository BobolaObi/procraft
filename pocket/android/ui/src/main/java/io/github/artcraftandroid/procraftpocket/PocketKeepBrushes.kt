package io.github.artcraftandroid.procraftpocket

import android.util.Log
import io.github.artcraftandroid.procraft.core.CanvasSessionInterface
import java.util.concurrent.atomic.AtomicReference
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/**
 * Keeps the brush library in its folder [dir] as it changes, off the main thread ([io]), one write at a time: the
 * system may end the app at any moment it is away, and what was only in the session's memory would go with it.
 * [failed] is told, once until a write works again, that the library couldn't be kept.
 */
class PocketKeepBrushes(
    private val dir: String,
    private val scope: CoroutineScope,
    private val io: CoroutineDispatcher = Dispatchers.IO,
    private val failed: () -> Unit,
) {
    private val writes = Mutex()
    private val libraryWaits = AtomicReference<CanvasSessionInterface?>(null)
    private val choicesWait = AtomicReference<CanvasSessionInterface?>(null)
    private var failing = false

    /** The library of [s] changed: kept whole. A write yet to start takes this change too. */
    fun changed(s: CanvasSessionInterface) = later(s, libraryWaits) { it.keepBrushes(dir) }

    /** Another brush of [s] is in use: the choices kept, the library as it was. */
    fun chosen(s: CanvasSessionInterface) = later(s, choicesWait) { it.keepBrushChoices(dir) }

    /** [s]'s library kept before going on, after the writes asked for already (the canvas closes next). */
    suspend fun now(s: CanvasSessionInterface) = write(s) { it.keepBrushes(dir) }

    /**
     * What [read] reads of the library's files, after the writes asked for already: an artwork opened while the last one's
     * brushes (a big set just brought in) were still being kept read the library without them, and kept it so later.
     */
    suspend fun <T> reading(read: () -> T): T = writes.withLock { read() }

    private fun later(s: CanvasSessionInterface, waits: AtomicReference<CanvasSessionInterface?>, keep: (CanvasSessionInterface) -> Boolean) {
        if (waits.getAndSet(s) === s) return
        scope.launch {
            write(s) {
                waits.compareAndSet(s, null)
                keep(it)
            }
        }
    }

    private suspend fun write(s: CanvasSessionInterface, keep: (CanvasSessionInterface) -> Boolean) {
        // begun, it ends even if the canvas or the app's screen goes meanwhile
        val kept = withContext(NonCancellable + io) {
            writes.withLock { runCatching { keep(s) }.onFailure { Log.e("ProCraftPocket", "keeping the brushes", it) }.getOrDefault(false) }
        }
        if (!kept && !failing) failed()
        failing = !kept
    }
}
