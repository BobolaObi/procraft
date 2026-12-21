package io.github.artcraftandroid.procraft.canvas

import android.view.MotionEvent
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.changedToDownIgnoreConsumed
import androidx.compose.ui.node.ModifierNodeElement
import androidx.compose.ui.node.PointerInputModifierNode
import androidx.compose.ui.unit.IntSize

/**
 * The canvas's part of a touch that began elsewhere: a finger holding the side bar's modify
 * button, then a finger or the pen landing on the canvas (□ + Touch, □ + Pen). The window's
 * events carry the held finger too, and the canvas's first pointer comes as another landing, not
 * a first one; the view holding the canvas passes on only a touch it saw begin, so none of it
 * would reach the canvas. Here each such event is cut down to the canvas's own pointers, its first
 * landing made a first one and the others' moves and lifts left out, as if it had come alone.
 */
class JoinedTouch {
    /** The canvas's pointers in the touch it joined (empty: none joined). */
    private val own = mutableSetOf<Int>()

    /** The pointers that were down elsewhere as it joined. */
    private val others = mutableSetOf<Int>()

    /** What the canvas gets of an event: [action] (its pointer index among those kept) with the pointers at [keep]. */
    class Cut(val action: Int, val keep: IntArray)

    /**
     * An event the canvas's place on the screen heard: [actionMasked] of the pointer at
     * [actionIndex], with the pointers [ids] down. [handed] says whether the view holding the
     * canvas passed on a touch still going (it goes on doing so, and nothing is joined meanwhile).
     * [here]: whether a pointer landing with it landed on the canvas, not on the interface over it.
     * Null: the canvas gets nothing of it here.
     */
    fun cut(actionMasked: Int, actionIndex: Int, ids: IntArray, handed: Boolean, here: Boolean = true): Cut? {
        if (actionMasked == MotionEvent.ACTION_DOWN) {
            // a touch that begins on the canvas: the view holding it passes it on
            own.clear()
            others.clear()
            return null
        }
        if (own.isEmpty() && (handed || actionMasked != MotionEvent.ACTION_POINTER_DOWN)) return null
        val id = ids.getOrNull(actionIndex)
        return when (actionMasked) {
            MotionEvent.ACTION_POINTER_DOWN -> {
                if (id == null) return null
                if (!here) {
                    if (own.isNotEmpty()) others += id
                    return null
                }
                if (own.isEmpty()) {
                    others.clear()
                    ids.filterTo(others) { it != id }
                }
                own += id
                others -= id
                ownCut(ids, id, MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN)
            }
            MotionEvent.ACTION_MOVE -> keep(ids).takeIf { it.isNotEmpty() }?.let { Cut(MotionEvent.ACTION_MOVE, it) }
            MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_UP -> {
                if (id == null || others.remove(id) || id !in own) return null
                ownCut(ids, id, MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP).also { own -= id }
            }
            MotionEvent.ACTION_CANCEL -> {
                val keep = keep(ids)
                own.clear()
                others.clear()
                keep.takeIf { it.isNotEmpty() }?.let { Cut(MotionEvent.ACTION_CANCEL, it) }
            }
            else -> null
        }
    }

    /** Whether a touch the view holding the canvas passed on is still going (it saw it begin). */
    private var handing = false

    /** An event the view holding the canvas passed on: it passes on the rest of that touch too. */
    fun handed(actionMasked: Int) {
        when (actionMasked) {
            MotionEvent.ACTION_DOWN -> handing = true
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> handing = false
        }
    }

    /** The pointers down that landed on the interface over the canvas, in a touch the canvas began. */
    private val elsewhere = mutableSetOf<Int>()

    /** The canvas's own pointers have all lifted, others still down elsewhere. */
    private var ownLifted = false

    /**
     * Pointer [id] landed in a touch the canvas began, [here] on it or on the interface over it (a
     * thumb on a slider while a finger paints): called before the view holding the canvas passes
     * the event on, whole, to [ownPart].
     */
    fun landed(id: Int, here: Boolean) {
        if (!here) elsewhere += id
    }

    /**
     * What the canvas gets of an event the view holding it passed on (as [cut]'s arguments): null for
     * all of it, a [Cut] with none kept for nothing. The pointers elsewhere are left out: taken for
     * the canvas's, a thumb on a slider took the finger's stroke back and moved the canvas.
     */
    fun ownPart(actionMasked: Int, actionIndex: Int, ids: IntArray): Cut? {
        if (elsewhere.isEmpty()) return null
        val keep = ids.indices.filter { ids[it] !in elsewhere }.toIntArray()
        val nothing = Cut(actionMasked, IntArray(0))
        val id = ids.getOrNull(actionIndex)
        return when (actionMasked) {
            MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_UP -> {
                val landing = actionMasked == MotionEvent.ACTION_POINTER_DOWN
                if (id == null) return nothing
                if (id in elsewhere) {
                    if (!landing) elsewhere -= id
                    return nothing
                }
                val (alone, among) = if (landing) MotionEvent.ACTION_DOWN to MotionEvent.ACTION_POINTER_DOWN else MotionEvent.ACTION_UP to MotionEvent.ACTION_POINTER_UP
                if (keep.size == 1) return Cut(alone, keep)
                Cut(among or (keep.indexOfFirst { ids[it] == id } shl MotionEvent.ACTION_POINTER_INDEX_SHIFT), keep)
            }
            // (called off: whatever the canvas has of it, nothing if its own have all lifted)
            MotionEvent.ACTION_CANCEL -> Cut(actionMasked, keep).also { elsewhere.clear() }
            else -> Cut(actionMasked, keep)
        }
    }

    /**
     * [e], passed on by the view holding the canvas, as the canvas's own: whole, cut down to its own
     * pointers (see [ownPart]), or not at all, to [take]; what that says, or true for none of it.
     */
    fun own(e: MotionEvent, take: (MotionEvent) -> Boolean): Boolean {
        val action = e.actionMasked
        if (action == MotionEvent.ACTION_DOWN) elsewhere.clear()
        if (elsewhere.isEmpty()) return take(e).also { ownLifted = false }
        val cut = ownPart(action, e.actionIndex, IntArray(e.pointerCount) { e.getPointerId(it) }) ?: return take(e)
        if (cut.keep.isEmpty()) return true
        // (the touch's end elsewhere never comes here: the view holding the canvas calls the touch off
        // as the next begins, with nothing of the canvas's left in it)
        if (action == MotionEvent.ACTION_CANCEL && ownLifted) return true
        ownLifted = cut.action == MotionEvent.ACTION_UP
        val part = part(e, cut.action, cut.keep)
        try {
            return take(part)
        } finally {
            part.recycle()
        }
    }

    /**
     * An event the canvas's place on the screen heard: its part of a touch it joined late, if any,
     * goes to [take]. [here]: whether a pointer landing with it landed there.
     */
    fun heard(e: MotionEvent, here: Boolean = true, take: (MotionEvent) -> Unit) {
        val action = e.actionMasked
        if (handing && action == MotionEvent.ACTION_POINTER_DOWN) landed(e.getPointerId(e.actionIndex), here)
        // (most events: a touch the canvas saw begin, a hover: nothing to cut, so nothing made)
        if (own.isEmpty() && action != MotionEvent.ACTION_DOWN && (handing || action != MotionEvent.ACTION_POINTER_DOWN)) return
        val cut = cut(action, e.actionIndex, IntArray(e.pointerCount) { e.getPointerId(it) }, handing, here) ?: return
        val part = part(e, cut.action, cut.keep)
        try {
            take(part)
        } finally {
            part.recycle()
        }
    }

    /** The touch called off (the canvas going away): nothing is joined. */
    fun forget() {
        own.clear()
        others.clear()
        elsewhere.clear()
        handing = false
    }

    /** The indices of the canvas's own pointers among [ids]. */
    private fun keep(ids: IntArray): IntArray = ids.indices.filter { ids[it] in own }.toIntArray()

    /** Pointer [id] of the canvas's landing or lifting: [alone] if it is the only one of the canvas's, else [among] it. */
    private fun ownCut(ids: IntArray, id: Int, alone: Int, among: Int): Cut {
        val keep = keep(ids)
        if (keep.size == 1) return Cut(alone, keep)
        val at = keep.indexOfFirst { ids[it] == id }
        return Cut(among or (at shl MotionEvent.ACTION_POINTER_INDEX_SHIFT), keep)
    }

    companion object {
        /** [e] cut down to its pointers at [keep], as [action], every batched sample kept (the caller recycles it). */
        fun part(e: MotionEvent, action: Int, keep: IntArray): MotionEvent {
            val props = Array(keep.size) { j -> MotionEvent.PointerProperties().also { e.getPointerProperties(keep[j], it) } }
            // sample h of the batch, or (-1) the latest
            fun coords(h: Int) = Array(keep.size) { j ->
                MotionEvent.PointerCoords().also { if (h < 0) e.getPointerCoords(keep[j], it) else e.getHistoricalPointerCoords(keep[j], h, it) }
            }
            val batch = e.historySize
            val first = if (batch > 0) 0 else -1
            val time = if (batch > 0) e.getHistoricalEventTime(0) else e.eventTime
            val out = MotionEvent.obtain(
                e.downTime, time, action, keep.size, props, coords(first), e.metaState, e.buttonState,
                e.xPrecision, e.yPrecision, e.deviceId, e.edgeFlags, e.source, e.flags,
            )
            for (h in 1 until batch) out.addBatch(e.getHistoricalEventTime(h), coords(h), e.metaState)
            if (batch > 0) out.addBatch(e.eventTime, coords(-1), e.metaState)
            return out
        }
    }
}

/**
 * Hears, for [JoinedTouch], each event of the pointers on the canvas's place on the screen, as the
 * window has it, before the view holding the canvas passes it on. It only listens: it consumes
 * nothing and has no say in the events' way, so that view goes on passing the canvas its touches
 * as it would alone. (A filter in their way, saying no to each touch, still consumed each hover of
 * a pen held over the canvas, and that view then passed on nothing of the next touch: the pen drew
 * nothing, nor a finger after it, and a tap closed no panel. #573, #574)
 * With each event, whether a pointer that lands with it landed there: the window's event has every
 * pointer, those on the interface over the canvas too.
 */
fun Modifier.joinsCanvasTouches(heard: (MotionEvent, Boolean) -> Unit): Modifier = this then CanvasTouchesHeard(heard)

private data class CanvasTouchesHeard(val heard: (MotionEvent, Boolean) -> Unit) : ModifierNodeElement<CanvasTouchesHeardNode>() {
    override fun create() = CanvasTouchesHeardNode(heard)

    override fun update(node: CanvasTouchesHeardNode) {
        node.heard = heard
    }
}

private class CanvasTouchesHeardNode(var heard: (MotionEvent, Boolean) -> Unit) : Modifier.Node(), PointerInputModifierNode {
    override fun onPointerEvent(pointerEvent: PointerEvent, pass: PointerEventPass, bounds: IntSize) {
        // once an event, on its way in
        if (pass != PointerEventPass.Initial) return
        // (its changes are only of the pointers that landed here)
        pointerEvent.motionEvent?.let { e -> heard(e, pointerEvent.changes.any { it.changedToDownIgnoreConsumed() }) }
    }

    override fun onCancelPointerInput() = Unit
}
