package io.github.artcraftandroid.procraft.canvas

import android.view.InputDevice
import android.view.MotionEvent
import android.view.View

/**
 * Keeps a pen's hover away from the interface while a finger holds one of its controls (a side slider being
 * dragged, the modify button held): the hover goes to the canvas alone, for its brush cursor.
 *
 * Compose takes an event from another device or tool after a finger's press for the end of that touch and calls it
 * off; the finger's next move then lands as a new touch. So a pen held over the canvas, its hover reaching the window
 * between a thumb's moves on the size slider, cut the drag into touches of one move each: the thumb stuck until the
 * finger was a finger's reach from it, then jumped to it (Discord, a Galaxy Tab with its pen in the other hand).
 * A touch the canvas holds is left as it was: there the hover is what sets a resting hand aside.
 */
class PenHoversAside {
    /** Whether a touch that isn't a pen's, and that the canvas doesn't hold, is down. */
    private var onInterface = false

    /**
     * A touch event the window passed on; [canvasHolds]: whether the canvas took that touch as it began (it was
     * passed its first landing).
     */
    fun touched(e: MotionEvent, canvasHolds: Boolean) {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> onInterface = !isPen(e) && !canvasHolds
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> onInterface = false
        }
    }

    /** Whether [e], an event of the window's that isn't a touch's, is a pen's hover to give the canvas alone. */
    fun takes(e: MotionEvent): Boolean = onInterface && e.actionMasked in HOVERS && isPen(e)

    private fun isPen(e: MotionEvent): Boolean =
        e.pointerCount > 0 &&
            (e.getToolType(0) == MotionEvent.TOOL_TYPE_STYLUS || e.getToolType(0) == MotionEvent.TOOL_TYPE_ERASER || e.isFromSource(InputDevice.SOURCE_STYLUS))

    companion object {
        private val HOVERS = setOf(MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE, MotionEvent.ACTION_HOVER_EXIT)

        /** [e] (the window's) given to [view]'s own hover handling, where [view] is on the window. */
        fun hoverOn(view: View, e: MotionEvent): Boolean {
            val at = IntArray(2).also(view::getLocationInWindow)
            val local = MotionEvent.obtain(e)
            return try {
                local.offsetLocation(-at[0].toFloat(), -at[1].toFloat())
                view.onHoverEvent(local)
            } finally {
                local.recycle()
            }
        }
    }
}
