package io.github.artcraftandroid.procraft.canvas

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/**
 * The eyedropper on the canvas while the colours under it are read, which takes longer than the finger waits: it is
 * shown ([show], null for gone) where the finger is at once, and a read's end changes only what it says. What is shown is
 * an [S], a read's answer an [R] ([landed] puts it in). Called on the main thread; [read] goes off it by itself.
 */
internal class PickReads<S : Any, R : Any>(
    private val scope: CoroutineScope,
    private val read: suspend (x: Float, y: Float) -> R?,
    private val landed: (S, R) -> S,
    private val show: (S?) -> Unit,
) {
    /** One opening of it: a read begun in one says nothing in the next. */
    private inner class Pick(var seen: S) {
        var wanted: Pair<Float, Float>? = null
        var job: Job? = null
        var cancelled = false
    }

    /** The one a finger holds. */
    private var held: Pick? = null

    /** The one shown: the one held, or one let go whose colour is still being read. */
    private var shown: Pick? = null

    /**
     * The finger is at ([x], [y]): shown there now ([place], from what is shown, null as it opens), and read there once
     * the read under way has ended, unless the finger has gone on by then.
     */
    fun move(x: Float, y: Float, place: (S?) -> S) {
        val pick = held?.also { it.seen = place(it.seen) } ?: Pick(place(null)).also { held = it }
        shown = pick
        show(pick.seen)
        pick.wanted = x to y
        if (pick.job?.isActive == true) return
        pick.job = scope.launch {
            while (true) {
                val (px, py) = pick.wanted ?: break
                pick.wanted = null
                val got = read(px, py) ?: continue
                if (pick.cancelled) break
                pick.seen = landed(pick.seen, got)
                if (shown === pick) show(pick.seen)
            }
        }
    }

    /**
     * The finger lifts: once the last point's colour is read, [taken] is told what it then says, and it goes, unless the
     * next has opened meanwhile. False when none was held.
     */
    fun letGo(taken: (S) -> Unit): Boolean {
        val pick = held ?: return false
        held = null
        fun ends() {
            if (pick.cancelled) return
            taken(pick.seen)
            leave(pick)
        }
        val job = pick.job
        if (job?.isActive == true) {
            scope.launch {
                job.join()
                ends()
            }
        } else {
            ends()
        }
        return true
    }

    /** It goes, taking nothing (nor what one let go was still reading). */
    fun cancel() {
        for (pick in listOfNotNull(held, shown)) {
            pick.cancelled = true
            pick.wanted = null
        }
        held = null
        shown?.let(::leave)
    }

    /** Something else is shown in its place (the Reference window's eyedropper). */
    fun giveWay() {
        shown = null
    }

    private fun leave(pick: Pick) {
        if (shown !== pick) return
        shown = null
        show(null)
    }
}
