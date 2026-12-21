package io.github.artcraftandroid.procraft.canvas

import android.app.Application
import android.content.Context
import android.os.Looper
import android.view.InputDevice
import android.view.MotionEvent
import android.view.View
import androidx.activity.ComponentActivity
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import io.github.artcraftandroid.procraft.ui.ActivityKnown
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.util.concurrent.TimeUnit

/**
 * #573, #574 and Discord (the full interface on 0.0.9: a pen drew nothing, a finger after it
 * nothing, a tap closed no panel; Pocket fine): the canvas's touches through Compose as the full
 * interface holds the canvas, with [joinsCanvasTouches] on it for a touch it joins late. A pen
 * held over the glass sends hovers before each touch; the canvas must still hear every touch that
 * lands on it, once, after any number of them. (The screen is 320 by 470 pixels, a pixel a point;
 * a 60-point box in the top left stands for the side bar's modify button.)
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class CanvasTouchesThroughComposeTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    /** What the canvas heard of touches, in order: "down 0", "move 0", "up 0" and so on. */
    private val heard = mutableListOf<String>()

    /** How many hovers reached the canvas. */
    private var hovers = 0

    private lateinit var canvas: TestCanvas

    /** The canvas view wired as [CanvasSurfaceView] is: its own touches, and its part of one it joins late. */
    private inner class TestCanvas(context: Context) : View(context) {
        val joined = JoinedTouch()

        override fun dispatchTouchEvent(e: MotionEvent): Boolean {
            joined.handed(e.actionMasked)
            return joined.own(e) { super.dispatchTouchEvent(it) }
        }

        override fun onTouchEvent(e: MotionEvent): Boolean {
            val ids = (0 until e.pointerCount).joinToString(",") { e.getPointerId(it).toString() }
            heard += "${name(e.actionMasked)} $ids"
            return true
        }

        override fun onHoverEvent(e: MotionEvent): Boolean {
            hovers++
            return true
        }
    }

    private fun name(action: Int) = when (action) {
        MotionEvent.ACTION_DOWN -> "down"
        MotionEvent.ACTION_POINTER_DOWN -> "pointer down"
        MotionEvent.ACTION_MOVE -> "move"
        MotionEvent.ACTION_UP -> "up"
        MotionEvent.ACTION_POINTER_UP -> "pointer up"
        MotionEvent.ACTION_CANCEL -> "cancel"
        else -> "action $action"
    }

    private fun show() {
        compose.setContent {
            Box(Modifier.fillMaxSize()) {
                AndroidView(
                    factory = { TestCanvas(it).also { view -> canvas = view } },
                    modifier = Modifier.fillMaxSize().joinsCanvasTouches { e, here -> canvas.joined.heard(e, here) { canvas.onTouchEvent(it) } },
                )
                // the modify button: a finger held there is the button's
                Box(
                    Modifier.size(60.dp).pointerInput(Unit) {
                        awaitEachGesture {
                            awaitFirstDown().consume()
                            do {
                                val event = awaitPointerEvent()
                                event.changes.forEach { it.consume() }
                            } while (event.changes.any { it.pressed })
                        }
                    },
                )
            }
        }
        compose.waitForIdle()
        val at = IntArray(2)
        canvas.getLocationInWindow(at)
        origin = at[0].toFloat() to at[1].toFloat()
    }

    /** Where the canvas's top left is in the window. */
    private var origin = 0f to 0f

    private var now = 0L
    private var downTime = 0L

    /** A pointer of an event: its id and where it is (pixels from the canvas's top left). */
    private class P(val id: Int, val x: Float, val y: Float)

    private fun event(action: Int, pen: Boolean, vararg pointers: P): MotionEvent {
        val props = Array(pointers.size) { i ->
            MotionEvent.PointerProperties().apply {
                id = pointers[i].id
                toolType = if (pen) MotionEvent.TOOL_TYPE_STYLUS else MotionEvent.TOOL_TYPE_FINGER
            }
        }
        val hover = action == MotionEvent.ACTION_HOVER_ENTER || action == MotionEvent.ACTION_HOVER_MOVE || action == MotionEvent.ACTION_HOVER_EXIT
        val coords = Array(pointers.size) { i ->
            MotionEvent.PointerCoords().apply {
                x = origin.first + pointers[i].x
                y = origin.second + pointers[i].y
                pressure = if (hover) 0f else 0.5f
                size = 0.05f
            }
        }
        val source = if (pen) InputDevice.SOURCE_STYLUS or InputDevice.SOURCE_TOUCHSCREEN else InputDevice.SOURCE_TOUCHSCREEN
        return MotionEvent.obtain(downTime, now, action, pointers.size, props, coords, 0, 0, 1f, 1f, if (pen) 9 else 5, 0, source, 0)
    }

    /** [e] sent into the window as the system does, a few milliseconds after the last. */
    private fun send(e: MotionEvent) {
        val root = compose.activity.window.decorView
        compose.runOnUiThread {
            if (e.isFromSource(InputDevice.SOURCE_CLASS_POINTER) && e.actionMasked in HOVERS) root.dispatchGenericMotionEvent(e) else root.dispatchTouchEvent(e)
        }
        e.recycle()
        shadowOf(Looper.getMainLooper()).idle()
        now += 4
    }

    private fun pointerAction(action: Int, index: Int) = action or (index shl MotionEvent.ACTION_POINTER_INDEX_SHIFT)

    /** The pen held over the canvas, moving, then let down to touch it (the hover's end comes with the touch). */
    private fun penHovers(x: Float, y: Float) {
        send(event(MotionEvent.ACTION_HOVER_ENTER, true, P(0, x, y)))
        for (i in 1..4) send(event(MotionEvent.ACTION_HOVER_MOVE, true, P(0, x + 3f * i, y + 2f * i)))
        send(event(MotionEvent.ACTION_HOVER_EXIT, true, P(0, x + 12f, y + 8f)))
    }

    /** A stroke of one pointer from ([x], [y]), moving right. */
    private fun stroke(pen: Boolean, x: Float, y: Float, id: Int = 0) {
        downTime = now
        send(event(MotionEvent.ACTION_DOWN, pen, P(id, x, y)))
        send(event(MotionEvent.ACTION_MOVE, pen, P(id, x + 20f, y)))
        send(event(MotionEvent.ACTION_MOVE, pen, P(id, x + 40f, y)))
        send(event(MotionEvent.ACTION_UP, pen, P(id, x + 40f, y)))
    }

    private val oneStroke = listOf("down 0", "move 0", "move 0", "up 0")

    @Test
    fun a_pen_held_over_the_canvas_then_touching_it_draws_each_time() {
        show()
        repeat(4) { i ->
            heard.clear()
            penHovers(120f, 150f + 40f * i)
            stroke(pen = true, 132f, 158f + 40f * i)
            assertEquals("pen stroke ${i + 1}, after its hover", oneStroke, heard)
        }
    }

    @Test
    fun a_finger_after_the_pen_hovered_reaches_the_canvas() {
        show()
        penHovers(120f, 150f)
        // the pen taken away: its hover ends on its own
        shadowOf(Looper.getMainLooper()).idleFor(50, TimeUnit.MILLISECONDS)
        now += 50
        repeat(3) { i ->
            heard.clear()
            stroke(pen = false, 100f, 200f + 50f * i)
            assertEquals("finger stroke ${i + 1}, after the pen hovered", oneStroke, heard)
        }
        // and a tap (as one closing a panel)
        heard.clear()
        downTime = now
        send(event(MotionEvent.ACTION_DOWN, false, P(0, 150f, 300f)))
        send(event(MotionEvent.ACTION_UP, false, P(0, 150f, 300f)))
        assertEquals(listOf("down 0", "up 0"), heard)
    }

    @Test
    fun the_pen_and_a_finger_taking_turns_are_each_heard_once() {
        show()
        repeat(3) { i ->
            heard.clear()
            penHovers(140f, 120f + 30f * i)
            stroke(pen = true, 152f, 128f + 30f * i)
            stroke(pen = false, 100f, 300f + 20f * i)
            assertEquals("round ${i + 1}", oneStroke + oneStroke, heard)
        }
        // the hovers still reach the canvas (its brush cursor)
        assertEquals(true, hovers > 0)
    }

    @Test
    fun fingers_alone_are_heard_once_each() {
        show()
        repeat(3) { i ->
            heard.clear()
            stroke(pen = false, 100f, 120f + 60f * i)
            assertEquals("stroke ${i + 1}", oneStroke, heard)
        }
        // two fingers on the canvas: one touch of two pointers, never more
        heard.clear()
        downTime = now
        send(event(MotionEvent.ACTION_DOWN, false, P(0, 100f, 200f)))
        send(event(pointerAction(MotionEvent.ACTION_POINTER_DOWN, 1), false, P(0, 100f, 200f), P(1, 200f, 200f)))
        send(event(MotionEvent.ACTION_MOVE, false, P(0, 90f, 200f), P(1, 210f, 200f)))
        send(event(pointerAction(MotionEvent.ACTION_POINTER_UP, 1), false, P(0, 90f, 200f), P(1, 210f, 200f)))
        send(event(MotionEvent.ACTION_UP, false, P(0, 90f, 200f)))
        assertEquals(listOf("down 0", "pointer down 0,1", "move 0,1", "pointer up 0,1", "up 0"), heard)
    }

    /**
     * #588 (OnePlus Pad 3: "the four-finger tap for full screen and other gesture controls don't
     * work"): fingers landing one after another and lifting (three and four, as the gestures'
     * taps, swipes and scrubs have them), with no pen near and just after the pen hovered: the
     * canvas hears each of their events once, every pointer in each (the shared touches' gesture
     * tests take it from there).
     */
    @Test
    fun three_and_four_fingers_reach_the_canvas_whole_before_and_after_the_pen_hovers() {
        show()
        for (afterPen in listOf(false, true)) {
            for (n in listOf(3, 4)) {
                heard.clear()
                if (afterPen) {
                    penHovers(200f, 100f)
                    shadowOf(Looper.getMainLooper()).idleFor(30, TimeUnit.MILLISECONDS)
                    now += 30
                }
                val at = { i: Int, dy: Float -> P(i, 60f + 60f * i, 200f + dy) }
                downTime = now
                send(event(MotionEvent.ACTION_DOWN, false, at(0, 0f)))
                for (i in 1 until n) {
                    send(event(pointerAction(MotionEvent.ACTION_POINTER_DOWN, i), false, *Array(i + 1) { at(it, 0f) }))
                }
                send(event(MotionEvent.ACTION_MOVE, false, *Array(n) { at(it, 30f) }))
                for (i in n - 1 downTo 1) {
                    send(event(pointerAction(MotionEvent.ACTION_POINTER_UP, i), false, *Array(i + 1) { at(it, 30f) }))
                }
                send(event(MotionEvent.ACTION_UP, false, at(0, 30f)))
                val ids = { k: Int -> (0 until k).joinToString(",") }
                val want = listOf("down 0") + (2..n).map { "pointer down ${ids(it)}" } + "move ${ids(n)}" +
                    (n downTo 2).map { "pointer up ${ids(it)}" } + "up 0"
                assertEquals("$n fingers, after the pen $afterPen", want, heard)
            }
        }
    }

    @Test
    fun the_modify_button_held_a_finger_then_the_pen_on_the_canvas_reach_it_alone() {
        // #567 kept: a finger holds the button, another finger (then the pen held over it) lands on
        // the canvas: the canvas hears that touch alone, once
        show()
        downTime = now
        send(event(MotionEvent.ACTION_DOWN, false, P(0, 30f, 30f)))
        send(event(pointerAction(MotionEvent.ACTION_POINTER_DOWN, 1), false, P(0, 30f, 30f), P(1, 150f, 200f)))
        send(event(MotionEvent.ACTION_MOVE, false, P(0, 30f, 30f), P(1, 170f, 200f)))
        send(event(pointerAction(MotionEvent.ACTION_POINTER_UP, 1), false, P(0, 30f, 30f), P(1, 170f, 200f)))
        assertEquals(listOf("down 1", "move 1", "up 1"), heard)
        send(event(MotionEvent.ACTION_UP, false, P(0, 30f, 30f)))
        assertEquals(listOf("down 1", "move 1", "up 1"), heard)
        // after it, the pen held over the canvas and touching it draws as ever
        heard.clear()
        penHovers(120f, 300f)
        stroke(pen = true, 132f, 308f)
        assertEquals(oneStroke, heard)
    }

    @Test
    fun a_thumb_on_a_button_while_a_finger_paints_leaves_the_stroke_alone() {
        // taken for a second finger on the canvas, it took the stroke back and moved the canvas
        show()
        downTime = now
        send(event(MotionEvent.ACTION_DOWN, false, P(0, 150f, 200f)))
        send(event(MotionEvent.ACTION_MOVE, false, P(0, 160f, 200f)))
        send(event(pointerAction(MotionEvent.ACTION_POINTER_DOWN, 1), false, P(0, 160f, 200f), P(1, 30f, 30f)))
        send(event(MotionEvent.ACTION_MOVE, false, P(0, 170f, 200f), P(1, 30f, 40f)))
        send(event(pointerAction(MotionEvent.ACTION_POINTER_UP, 1), false, P(0, 170f, 200f), P(1, 30f, 40f)))
        send(event(MotionEvent.ACTION_MOVE, false, P(0, 180f, 200f)))
        send(event(MotionEvent.ACTION_UP, false, P(0, 180f, 200f)))
        assertEquals(listOf("down 0", "move 0", "move 0", "move 0", "up 0"), heard)
        // and the touch after it is whole again
        heard.clear()
        stroke(pen = false, 100f, 300f)
        assertEquals(oneStroke, heard)
    }

    @Test
    fun the_finger_lifted_and_landing_again_under_a_held_thumb_paints_again() {
        show()
        downTime = now
        send(event(MotionEvent.ACTION_DOWN, false, P(0, 150f, 200f)))
        send(event(pointerAction(MotionEvent.ACTION_POINTER_DOWN, 1), false, P(0, 150f, 200f), P(1, 30f, 30f)))
        send(event(pointerAction(MotionEvent.ACTION_POINTER_UP, 0), false, P(0, 150f, 200f), P(1, 30f, 30f)))
        assertEquals(listOf("down 0", "up 0"), heard)
        heard.clear()
        send(event(pointerAction(MotionEvent.ACTION_POINTER_DOWN, 0), false, P(0, 120f, 250f), P(1, 30f, 30f)))
        send(event(MotionEvent.ACTION_MOVE, false, P(0, 140f, 250f), P(1, 30f, 30f)))
        send(event(pointerAction(MotionEvent.ACTION_POINTER_UP, 0), false, P(0, 140f, 250f), P(1, 30f, 30f)))
        send(event(MotionEvent.ACTION_UP, false, P(1, 30f, 30f)))
        assertEquals(listOf("down 0", "move 0", "up 0"), heard)
        heard.clear()
        stroke(pen = false, 100f, 300f)
        assertEquals(oneStroke, heard)
    }

    private companion object {
        val HOVERS = setOf(MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE, MotionEvent.ACTION_HOVER_EXIT)
    }
}
