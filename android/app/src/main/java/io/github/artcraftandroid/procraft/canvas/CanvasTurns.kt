package io.github.artcraftandroid.procraft.canvas

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * What the app's own thread does with the canvas in one go (a brush chosen, the studio opened, a set
 * renamed), without waiting for it: done at once while the canvas is [free], else once it is, waited
 * for ([awaitFree]) on a thread of its own, in the order asked. The app's thread waiting on a canvas
 * something holds for long freezes the interface, and past ten seconds Android offers to end the app.
 * [scope] runs on the app's own thread, the only one this is used from.
 */
internal class CanvasTurns(
    private val scope: CoroutineScope,
    private val aside: CoroutineDispatcher = Dispatchers.Default,
) {
    private class Turn(val free: () -> Boolean, val awaitFree: () -> Unit, val run: () -> Unit)

    private val waiting = ArrayDeque<Turn>()
    private var taking = false

    fun take(free: () -> Boolean, awaitFree: () -> Unit, run: () -> Unit) {
        if (waiting.isEmpty() && free()) {
            run()
            return
        }
        waiting.addLast(Turn(free, awaitFree, run))
        if (taking) return
        taking = true
        scope.launch {
            try {
                while (true) {
                    val next = waiting.firstOrNull() ?: break
                    withContext(aside) { next.awaitFree() }
                    // (held again meanwhile: waited for again)
                    if (!next.free()) continue
                    waiting.removeFirst()
                    next.run()
                }
            } finally {
                taking = false
            }
        }
    }
}
