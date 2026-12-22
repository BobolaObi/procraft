package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import io.github.artcraftandroid.procraft.core.TextHandle
import io.github.artcraftandroid.procraft.core.TextSide

// The touches on a text being edited, the same in both interfaces.

/** Half a finger's target (44 dp across): how near a handle of the letters chosen, or the caret, a finger takes it. */
internal const val HANDLE_REACH_DP = 22f

/** Fingers tapped outside the box this quickly (ms) undo or redo, as on the canvas. */
private const val EDIT_TAP_MS = 300L

/** Taps on the text this near the last one (dp, the platform's double-tap reach) count on from it. */
private const val TAPS_REACH_DP = 100f

/** A text being edited, as its touches change it: window pixels throughout. */
internal interface TouchedText {
    /** The handle (or the caret) a finger at [at] takes: within [reach] of it, no side's dot within [sideReach] nearer. */
    fun handleAt(at: Offset, reach: Float, sideReach: Float): TextHandle?
    fun beginHandle(handle: TextHandle, from: Offset): Boolean
    fun dragHandle(to: Offset)

    fun sideAt(at: Offset, reach: Float): TextSide?
    fun beginSide(side: TextSide, from: Offset): Boolean
    fun dragSide(to: Offset)
    fun endSide()

    /** Whether the text's box is under [at]. */
    fun holds(at: Offset): Boolean
    fun move(from: Offset, to: Offset)

    /** The text was touched: the keyboard is wanted back. */
    fun touched()

    /** [taps] quick taps in a row at [at]: the caret there, the word, all of it. */
    fun tap(at: Offset, taps: Int)

    /** One finger outside the box ends the edit, two tapped there undo and three redo. */
    fun end()
    fun undo()
    fun redo()
}

/** The taps on the text so far: how many in a row, and when (ms) and where the last was let go. */
private class TextTaps {
    var count = 0
    var lastUp = 0L
    var lastAt = Offset.Zero
}

/**
 * How many taps in a row a tap pressed at [downAt] (ms) at [at] makes, after [before] of them
 * the last of which was let go at [lastUp] at [lastAt]: one more when it comes within [timeout]
 * ms and [reach] pixels of that, else the first again; after three, the next is the first.
 */
internal fun tapsCounted(before: Int, lastUp: Long, lastAt: Offset, downAt: Long, at: Offset, timeout: Long, reach: Float): Int =
    if (before in 1..2 && downAt - lastUp in 0..timeout && (at - lastAt).getDistance() <= reach) before + 1 else 1

/**
 * Pixels a dp for a finger's reach: the screen's own, as a finger is no smaller where the interface
 * is shown smaller; the interface's where that is larger, its handles being larger too.
 */
@Composable
internal fun fingerDensity(): Float = maxOf(LocalView.current.resources.displayMetrics.density, LocalDensity.current.density)

/**
 * The touches on [text] being edited, over all of the window. A finger near a handle of the letters
 * chosen (or the caret) drags that, one near a side's dot (within [sideReachDp]) the side, the
 * nearer of them; anywhere else in the box it moves the text; each past the touch slop, let go
 * before that it is a tap on the text. Outside the box a tap ends the edit. [density] as
 * [fingerDensity] gives it.
 */
internal fun Modifier.textTouches(text: TouchedText, density: Float, sideReachDp: Float): Modifier = pointerInput(text, density) {
    val taps = TextTaps()
    val sideReach = sideReachDp * density
    awaitEachGesture {
        val down = awaitFirstDown()
        // let go at upAt (ms) without moving: a tap on the text, counted on from the last
        fun tapped(upAt: Long) {
            if (upAt - down.uptimeMillis > viewConfiguration.longPressTimeoutMillis) return
            taps.count = tapsCounted(
                taps.count, taps.lastUp, taps.lastAt, down.uptimeMillis, down.position,
                viewConfiguration.doubleTapTimeoutMillis, TAPS_REACH_DP * density,
            )
            taps.lastUp = upAt
            taps.lastAt = down.position
            text.tap(down.position, taps.count)
        }
        val handle = text.handleAt(down.position, HANDLE_REACH_DP * density, sideReach)
        val side = if (handle == null) text.sideAt(down.position, sideReach) else null
        if (handle != null || side != null) {
            down.consume()
            var dragging = false
            val upAt = follow(down) { at ->
                if (!dragging && (at - down.position).getDistance() > viewConfiguration.touchSlop) {
                    dragging = if (handle != null) text.beginHandle(handle, down.position) else side != null && text.beginSide(side, down.position)
                }
                if (dragging) if (handle != null) text.dragHandle(at) else text.dragSide(at)
            }
            // a tap on a handle or a dot is a tap on the text
            if (!dragging) {
                text.touched()
                upAt?.let { tapped(it) }
            } else if (side != null) {
                text.endSide()
            }
            return@awaitEachGesture
        }
        if (!text.holds(down.position)) {
            outside(down, text)
            return@awaitEachGesture
        }
        text.touched()
        // dragged past the slop, the text follows; let go before that, a tap chooses letters
        var last = down.position
        var moving = false
        while (true) {
            val c = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
            if (!c.pressed) {
                if (!moving) tapped(c.uptimeMillis)
                break
            }
            moving = moving || (c.position - down.position).getDistance() > viewConfiguration.touchSlop
            if (moving) {
                text.move(last, c.position)
                last = c.position
            }
            c.consume()
        }
    }
}

/** [moved] told of each place the finger of [down] goes, its last too; when it was let go (ms), none if it was taken away. */
private suspend fun AwaitPointerEventScope.follow(down: PointerInputChange, moved: (Offset) -> Unit): Long? {
    while (true) {
        val c = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: return null
        // before looking whether it lifted: a finger's lift can carry its last move
        moved(c.position)
        c.consume()
        if (!c.pressed) return c.uptimeMillis
    }
}

/**
 * A touch outside the box: one finger there ends the edit, keeping it; two tapped undo and three
 * redo inside it (a width changed goes back a step at a time), as on the canvas.
 */
private suspend fun AwaitPointerEventScope.outside(down: PointerInputChange, text: TouchedText) {
    var most = 1
    var moved = false
    var lastAt = down.uptimeMillis
    // where each finger came down
    val from = mutableMapOf(down.id to down.position)
    while (true) {
        val e = awaitPointerEvent()
        most = maxOf(most, e.changes.count { it.pressed })
        for (c in e.changes) {
            val at = from.getOrPut(c.id) { c.position }
            moved = moved || (c.position - at).getDistance() > viewConfiguration.touchSlop
            lastAt = maxOf(lastAt, c.uptimeMillis)
        }
        if (e.changes.none { it.pressed }) break
    }
    val tapped = !moved && lastAt - down.uptimeMillis <= EDIT_TAP_MS
    when {
        most == 1 -> text.end()
        most == 2 && tapped -> text.undo()
        most >= 3 && tapped -> text.redo()
    }
}
