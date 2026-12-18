package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.Dp
import io.github.artcraftandroid.procraft.canvas.CanvasViewModel
import io.github.artcraftandroid.procraft.core.SideSliderTap
import io.github.artcraftandroid.procraft.core.sideSliderCarriesOn
import io.github.artcraftandroid.procraft.core.sideSliderDragShare
import io.github.artcraftandroid.procraft.core.sideSliderDrags
import io.github.artcraftandroid.procraft.core.sideSliderLand
import io.github.artcraftandroid.procraft.core.sideSliderLift
import kotlinx.coroutines.withTimeoutOrNull

/**
 * The side slider rules a [BrushSlider]'s touch goes by, as the core has them (`side_slider.rs`): where a touch
 * landing jumps the thumb to, when it drags, how much of a drag out to the side moves it, what a lift does, and
 * whether a touch carries on one the system took back. Points and the slider's values throughout.
 */
interface SideSliderRules {
    fun land(at: Float, fromThumb: Float, pen: Boolean, thumb: Float, notches: List<Float>): Float?
    fun drags(along: Float): Boolean
    fun dragShare(across: Float): Float
    fun lift(at: Float, value: Float, thumb: Float, jumped: Boolean, dragged: Boolean, seconds: Double, panelUp: Boolean): SideSliderTap?
    fun carriesOn(seconds: Double, apart: Float): Boolean
}

/** The core's side slider rules. */
object CoreSideSliderRules : SideSliderRules {
    override fun land(at: Float, fromThumb: Float, pen: Boolean, thumb: Float, notches: List<Float>) = sideSliderLand(at, fromThumb, pen, thumb, notches)
    override fun drags(along: Float) = sideSliderDrags(along)
    override fun dragShare(across: Float) = sideSliderDragShare(across)
    override fun lift(at: Float, value: Float, thumb: Float, jumped: Boolean, dragged: Boolean, seconds: Double, panelUp: Boolean) =
        sideSliderLift(at, value, thumb, jumped, dragged, seconds, panelUp)
    override fun carriesOn(seconds: Double, apart: Float) = sideSliderCarriesOn(seconds, apart)
}

/**
 * What a side slider keeps of its last touch when the system took it back (it never lifted): where it was last
 * (the slider's own pixels), when (uptime, milliseconds), what touched (a finger or the pen) and where it had taken
 * the value. A touch of the same kind landing moments later near it is that one again ([SideSliderRules.carriesOn]).
 */
class SideSliderCarry {
    internal var at: Offset? = null
    internal var time = 0L
    internal var type = PointerType.Touch
    internal var raw = 0f
}

/**
 * A side slider's touch, as the core's side slider rules ([rules]) say; the track [height] long, its thumb
 * [thumbHeight] tall [thumbInset] in from its ends, at the [value] it reads now (1 at the top), each change told to
 * [change]. A touch landing well off the thumb takes it there at once (and its [panel] away), the pen's from closer
 * by than a finger's; one gone a few points along drags it from there, finer the farther out to the side the finger
 * goes, and so does one that lands on or near the thumb, from where the thumb is. Dragged or held still, its panel
 * comes up; held, it stays up when the finger lifts, and let go after a drag, it fades away; its thumb tapped quickly
 * brings the panel up, or takes it away. A value dragged near one of its [notches] is pulled onto it.
 *
 * A touch the system takes back is no lift: its panel stays up, and the same finger reported again moments later
 * near it ([carry]) carries the drag on from where it was, as if it had never been taken. (A thumb's wide contact
 * taken for a palm for a moment, or a pen's hover over the canvas reaching the window in between, cut one drag into
 * many touches: each landed again, the thumb stuck until the finger was a finger's reach away, then jumped to it.)
 */
fun Modifier.sideSliderTouch(
    height: Dp,
    thumbHeight: Dp,
    thumbInset: Dp,
    value: () -> Float,
    change: (Float) -> Unit,
    panel: () -> SliderPanelHooks?,
    notches: () -> List<Float>,
    carry: SideSliderCarry,
    rules: SideSliderRules = CoreSideSliderRules,
): Modifier = pointerInput(height, thumbHeight, thumbInset, carry, rules) {
    val travel = (height - thumbHeight - thumbInset * 2).toPx()
    fun near(v: Float, reach: Float = CanvasViewModel.NOTCH_NEAR) =
        notches().filter { kotlin.math.abs(it - v) < reach }.minByOrNull { kotlin.math.abs(it - v) }
    awaitEachGesture {
        val down = awaitFirstDown()
        down.consume()
        val inset = thumbInset.toPx()
        val half = thumbHeight.toPx() / 2f
        // the thumb's reach either side of its middle, in the slider's values
        val reach = half / travel
        // where a point on the track stands for (the thumb's middle there)
        fun valueAt(y: Float) = 1f - (y - inset - half) / travel
        // as it was when the touch landed
        val from = value()
        val panelWasUp = panel()?.up?.invoke() == true
        // where the finger has taken it, before a notch pulls it in
        var raw = from
        // the finger's last place along the slider that the thumb has followed
        var last = down.position.y
        var dragged = false
        var jumped = false

        /** The thumb moved by the finger's way along the slider to [to], finer the farther out to the side it is. */
        fun dragTo(to: Offset) {
            val dy = to.y - last
            if (dy == 0f) return
            last = to.y
            val across = (to.x - size.width / 2f).toDp().value
            raw = (raw - dy / travel * rules.dragShare(across)).coerceIn(0f, 1f)
            change(near(raw) ?: raw)
        }

        // the same finger, reported again moments after the system took it back near where it was: it carries on,
        // the way it came meanwhile with it
        val taken = carry.at?.takeIf { carry.type == down.type }
        carry.at = null
        if (taken != null && rules.carriesOn((down.uptimeMillis - carry.time) / 1000.0, (down.position - taken).getDistance().toDp().value)) {
            raw = carry.raw
            last = taken.y
            dragged = true
            panel()?.show()
            dragTo(down.position)
        } else {
            // landing well off the thumb (points from its middle; the pen's reach is shorter, landing where it
            // points), the thumb goes there at once, onto a notch it lands on, and a panel up goes
            val thumbY = inset + half + travel * (1f - from)
            val off = kotlin.math.hypot(down.position.x - size.width / 2f, down.position.y - thumbY).toDp().value
            val pen = down.type == PointerType.Stylus || down.type == PointerType.Eraser
            val landed = rules.land(valueAt(down.position.y), off, pen, reach, notches())
            if (landed != null) {
                raw = landed
                change(landed)
                panel()?.hide()
                jumped = true
            }
        }
        var lastAt = down.position
        var liftedAt = down.uptimeMillis
        var held = false
        var lifted = false
        // the system took the touch back (the pen coming near takes the screen from a finger): it wasn't lifted, so
        // the panel stays up for the pen to tap its +, and the finger may yet carry on
        var takenBack = false
        // follows the finger; false once it is lifted. Another pointer's event (the pen hovering in) isn't this touch's.
        suspend fun AwaitPointerEventScope.follow(): Boolean {
            val c = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: return true
            // (a touch taken back ends where it last was, when it was last there)
            lastAt = c.position
            if (!c.pressed) {
                liftedAt = c.uptimeMillis
                // a cancelled touch ends already consumed; a lift doesn't
                takenBack = c.isConsumed
                return false
            }
            // gone a few points along, it drags the thumb: the whole way from where it landed (a finger's wobble as
            // it taps moves nothing)
            if (!dragged && rules.drags((c.position.y - down.position.y).toDp().value)) {
                dragged = true
                panel()?.show()
            }
            if (dragged) dragTo(c.position)
            c.consume()
            return true
        }
        withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
            while (!lifted && !dragged) lifted = !follow()
        }
        // held still: the panel comes up
        if (!lifted && !dragged) {
            held = true
            panel()?.show()
        }
        while (!lifted) lifted = !follow()
        // a touch the system took wasn't let go: the panel stays up for the pen to tap its +; held still, it stays up
        // too
        if (takenBack) {
            carry.at = lastAt
            carry.time = liftedAt
            carry.type = down.type
            carry.raw = raw
            panel()?.show()
        } else if (!held) {
            // a quick tap on the thumb brings the panel up or takes it away (a jump was done as it landed)
            val seconds = (liftedAt - down.uptimeMillis) / 1000.0
            when (rules.lift(valueAt(lastAt.y), from, reach, jumped, dragged, seconds, panelWasUp)) {
                is SideSliderTap.Panel -> panel()?.show()
                is SideSliderTap.ClosePanel -> panel()?.hide()
                // let go after a drag, its panel fades away (#546)
                is SideSliderTap.FadePanel -> panel()?.fade?.invoke()
                else -> Unit
            }
        }
    }
}
