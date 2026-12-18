package io.github.artcraftandroid.procraft.ui

import android.app.Application
import android.content.Context
import android.os.Looper
import android.view.MotionEvent
import android.view.View
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import io.github.artcraftandroid.procraft.canvas.PenHoversAside
import io.github.artcraftandroid.procraft.core.SideSliderTap
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import kotlin.math.abs

/**
 * Discord (a Galaxy Tab, its pen in one hand, the other's thumb on the side bar's size slider: "doesn't slide
 * smoothly", the size jumping 0%, 80%, 100%, 2%): a thumb's drags on a side slider ([sideSliderTouch]) replayed as the
 * window has them, at 90 Hz and at 30 Hz (a touchscreen's 250 Hz samples batched into each frame's move), a thumb's
 * wide contact landing near the thumb, up past the top end, down to the bottom end and back. However the drag reaches
 * the window, the thumb follows it as one unbroken drag would: within half a point of it after every move.
 *
 * - Alone, it always did (the size curve, the pace and the slop are not the jumps).
 * - With the pen held over the canvas, its hover reached the window between the thumb's moves (as on the Legion's
 *   Android): Compose called the thumb's touch off at each, the next move landed as a new touch, and the thumb stuck
 *   until the finger was a finger's reach from it, then jumped to it. The activity now gives such a hover to the
 *   canvas alone ([PenHoversAside]).
 * - Taken back by the system for a moment (a thumb's wide contact taken for a palm) and reported again, the thumb's
 *   new landing jumped the thumb against the drag (or waited out the slop again). It now carries on ([SideSliderCarry]).
 *
 * The screen is 320 by 470 pixels, a pixel a point; the slider 40 by 170 at (5, 100), its thumb 18 tall, 4 in.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class SideSliderThumbTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    /** The core's side slider rules (`side_slider.rs`) as numbers: its library doesn't load on the JVM. */
    private object Rules : SideSliderRules {
        override fun land(at: Float, fromThumb: Float, pen: Boolean, thumb: Float, notches: List<Float>): Float? {
            val reach = if (pen) 17f else 25f
            return if (!at.isFinite() || !fromThumb.isFinite() || abs(fromThumb) <= reach) null else at.coerceIn(0f, 1f)
        }

        override fun drags(along: Float) = abs(along) >= SLOP

        override fun dragShare(across: Float): Float {
            val d = abs(across)
            return when {
                !d.isFinite() -> 0.01f
                d <= 52f -> 1f
                else -> ((52f / d) * (52f / d)).coerceAtLeast(0.01f)
            }
        }

        override fun lift(at: Float, value: Float, thumb: Float, jumped: Boolean, dragged: Boolean, seconds: Double, panelUp: Boolean): SideSliderTap? =
            if (dragged) SideSliderTap.FadePanel else null

        override fun carriesOn(seconds: Double, apart: Float) = seconds.isFinite() && seconds in 0.0..0.25 && abs(apart) <= 30.0 + 2000.0 * seconds
    }

    private var value by mutableFloatStateOf(0.5f)
    private val panelSaid = mutableListOf<String>()
    private val hooks = SliderPanelHooks(show = { panelSaid += "show" }, hide = { panelSaid += "hide" }, up = { false }, fade = { panelSaid += "fade" })
    private lateinit var canvas: TestCanvas
    private var sliderAt = Offset.Zero

    /** The canvas under the bars: whether it holds a touch, and the pen's hovers it had. */
    private class TestCanvas(context: Context) : View(context) {
        var holds = false
        var hovers = 0

        override fun dispatchTouchEvent(e: MotionEvent): Boolean {
            holds = e.actionMasked != MotionEvent.ACTION_UP && e.actionMasked != MotionEvent.ACTION_CANCEL
            return super.dispatchTouchEvent(e)
        }

        override fun onTouchEvent(e: MotionEvent) = true

        override fun onHoverEvent(e: MotionEvent): Boolean {
            hovers++
            return true
        }
    }

    /** The activity's way with a pen's hover while a finger holds the interface (none: each goes to the window). */
    private var aside: PenHoversAside? = PenHoversAside()

    private fun show() {
        val carry = SideSliderCarry()
        compose.setContent {
            Box(Modifier.fillMaxSize()) {
                AndroidView(factory = { TestCanvas(it).also { v -> canvas = v } }, modifier = Modifier.fillMaxSize())
                Box(
                    Modifier.offset(5.dp, 100.dp).size(40.dp, HEIGHT.dp)
                        .onGloballyPositioned { sliderAt = it.positionInWindow() }
                        .sideSliderTouch(HEIGHT.dp, 18.dp, 4.dp, { value }, { value = it }, { hooks }, { emptyList() }, carry, Rules),
                )
            }
        }
        compose.waitForIdle()
    }

    /** [e] into the window as the system gives it, then through the activity's own way with it (see MainActivity). */
    private fun send(e: MotionEvent) {
        val root = compose.activity.window.decorView
        compose.runOnUiThread {
            if (e.actionMasked in HOVERS) {
                val a = aside
                if (a != null && a.takes(e)) PenHoversAside.hoverOn(canvas, e) else root.dispatchGenericMotionEvent(e)
            } else {
                root.dispatchTouchEvent(e)
                aside?.touched(e, canvas.holds)
            }
        }
        e.recycle()
        shadowOf(Looper.getMainLooper()).idle()
    }

    private var downTime = 0L

    /** The input clock (milliseconds): each drag starts later than the last ended. */
    private var clock = 10_000L

    /** The thumb's event: its samples at their times (the slider's own points; the last is the event's own). */
    private fun thumb(action: Int, samples: List<Pair<Long, Offset>>, pen: Boolean = false): MotionEvent {
        val props = arrayOf(MotionEvent.PointerProperties().apply { id = 0; toolType = if (pen) MotionEvent.TOOL_TYPE_STYLUS else MotionEvent.TOOL_TYPE_FINGER })
        // a thumb's wide contact, laid along it
        fun coords(at: Offset) = arrayOf(
            MotionEvent.PointerCoords().apply {
                x = sliderAt.x + at.x
                y = sliderAt.y + at.y
                pressure = 0.4f
                size = 0.35f
                touchMajor = 62f
                touchMinor = 46f
                orientation = 0.6f
            },
        )
        val (t0, p0) = samples.first()
        val source = if (pen) android.view.InputDevice.SOURCE_STYLUS or android.view.InputDevice.SOURCE_TOUCHSCREEN else android.view.InputDevice.SOURCE_TOUCHSCREEN
        val e = MotionEvent.obtain(downTime, t0, action, 1, props, coords(p0), 0, 0, 1f, 1f, if (pen) PEN_DEVICE else THUMB_DEVICE, 0, source, 0)
        for ((t, p) in samples.drop(1)) e.addBatch(t, coords(p), 0)
        return e
    }

    /** The pen held over the canvas, out to the right of the bar. */
    private fun penHover(action: Int, time: Long): MotionEvent {
        val props = arrayOf(MotionEvent.PointerProperties().apply { id = 0; toolType = MotionEvent.TOOL_TYPE_STYLUS })
        val coords = arrayOf(MotionEvent.PointerCoords().apply { x = 250f + (time % 40) / 4f; y = 300f; pressure = 0f })
        val source = android.view.InputDevice.SOURCE_STYLUS or android.view.InputDevice.SOURCE_TOUCHSCREEN
        return MotionEvent.obtain(time, time, action, 1, props, coords, 0, 0, 1f, 1f, PEN_DEVICE, 0, source, 0)
    }

    /**
     * Where the thumb is [t] ms into its drag (the slider's own points: across from its left, down from its top):
     * landing 4 below the thumb's middle and 10 left of the track's, up 120 (31 past the top end) in 350 ms, down 200
     * (to the bottom end) in 300, up 60 in 400, wobbling 4 across.
     */
    private fun thumbAt(t: Long): Offset {
        fun ease(f: Double) = 0.5 - 0.5 * kotlin.math.cos(Math.PI * f.coerceIn(0.0, 1.0))
        val y = when {
            t <= 350 -> 89.0 - 120.0 * ease(t / 350.0)
            t <= 650 -> -31.0 + 200.0 * ease((t - 350) / 300.0)
            else -> 169.0 - 60.0 * ease((t - 650) / 400.0)
        }
        return Offset((10.0 + 4.0 * kotlin.math.sin(t / 60.0)).toFloat(), y.toFloat())
    }

    /** What a drag did: the thumb's largest step at one move and the finger's, and how far it was ever from one unbroken drag. */
    private data class Done(val step: Float, val fingerStep: Float, val apart: Float)

    /**
     * The thumb's drag at [hz] frames a second, each frame's move carrying the touchscreen's samples since the last;
     * with the pen hovering over the canvas between them ([pen]), or the system taking the touch back at [takenAt] ms
     * for [blackout] ms and then reporting the thumb again as a new touch. The slider's value after each move is held
     * against one unbroken drag of the same moves (the slop gone, then 1:1, held at the ends).
     */
    private fun drag(hz: Int, pen: Boolean = false, takenAt: Long? = null, blackout: Long = 40): Done {
        value = 0.5f
        compose.waitForIdle()
        val frame = 1000.0 / hz
        val start = clock
        clock += DRAG_MS + 2_000
        downTime = start
        // the unbroken drag: the slop gone (5 along from the landing), then 1:1 along the 144 the thumb travels
        var ideal = 0.5f
        var dragging = false
        var lastY = thumbAt(0).y
        val landY = lastY
        fun follow(at: Offset) {
            if (!dragging && abs(at.y - landY) >= SLOP) dragging = true
            if (dragging) {
                ideal = (ideal - (at.y - lastY) / TRAVEL).coerceIn(0f, 1f)
                lastY = at.y
            }
        }
        var step = 0f
        var fingerStep = 0f
        var apart = 0f
        var was = value
        var fingerWas = thumbAt(0)
        fun heldAgainst(at: Offset) {
            follow(at)
            step = maxOf(step, abs(value - was) * TRAVEL)
            fingerStep = maxOf(fingerStep, abs(at.y - fingerWas.y))
            apart = maxOf(apart, abs(value - ideal) * TRAVEL)
            was = value
            fingerWas = at
        }
        send(thumb(MotionEvent.ACTION_DOWN, listOf(start to thumbAt(0))))
        if (pen) send(penHover(MotionEvent.ACTION_HOVER_ENTER, start + 2))
        var sampled = 0L
        var frameNo = 1
        var taken = false
        var cutUntil = -1L
        val hangsAt = System.nanoTime() + DRAG_LONGEST_MS * 1_000_000
        // (to the drag's last whole sample: a frame past it has none)
        while (sampled + SAMPLE_MS <= DRAG_MS) {
            check(System.nanoTime() < hangsAt) { "the drag's replay hung at $sampled ms of $DRAG_MS" }
            val until = minOf(DRAG_MS, (frameNo * frame).toLong())
            val samples = mutableListOf<Pair<Long, Offset>>()
            while (sampled + SAMPLE_MS <= until) {
                sampled += SAMPLE_MS
                samples += (start + sampled) to thumbAt(sampled)
            }
            frameNo++
            if (samples.isEmpty()) continue
            val now = samples.last().first - start
            if (takenAt != null && !taken && now >= takenAt) {
                // the system takes the thumb back (no lift), then reports it again as a new touch
                taken = true
                send(thumb(MotionEvent.ACTION_CANCEL, listOf(samples.last())))
                cutUntil = now + blackout
                continue
            }
            if (now < cutUntil) continue
            if (cutUntil >= 0) {
                cutUntil = -1
                downTime = samples.last().first
                send(thumb(MotionEvent.ACTION_DOWN, listOf(samples.last())))
            } else {
                send(thumb(MotionEvent.ACTION_MOVE, samples))
            }
            heldAgainst(samples.last().second)
            if (pen) send(penHover(MotionEvent.ACTION_HOVER_MOVE, samples.last().first + 3))
        }
        send(thumb(MotionEvent.ACTION_UP, listOf((start + DRAG_MS) to thumbAt(DRAG_MS))))
        if (pen) send(penHover(MotionEvent.ACTION_HOVER_EXIT, start + DRAG_MS + 5))
        return Done(step, fingerStep, apart)
    }

    private fun check(name: String, done: Done) {
        println(
            "side slider, $name: the thumb's largest step at one move %.1f pt (the finger's %.1f), at most %.2f pt from one unbroken drag"
                .format(done.step, done.fingerStep, done.apart),
        )
        assertTrue("$name: ${done.apart} pt from one unbroken drag", done.apart <= 0.5f)
        // never more at one move than the finger went, but for the slop it caught up with once
        assertTrue("$name: a step of ${done.step} pt where the finger went ${done.fingerStep}", done.step <= done.fingerStep + SLOP + 0.5f)
    }

    @Test
    fun a_thumb_s_drag_alone_follows_it_at_90_and_30_hz() {
        show()
        for (hz in listOf(90, 30)) check("$hz Hz", drag(hz))
        // let go after a drag, its panel fades
        assertEquals("fade", panelSaid.last())
    }

    @Test
    fun a_thumb_s_drag_with_the_pen_held_over_the_canvas_follows_it_and_the_canvas_has_the_hover() {
        show()
        for (hz in listOf(90, 30)) {
            val hovers = canvas.hovers
            check("$hz Hz, the pen hovering", drag(hz, pen = true))
            // the brush cursor still follows the pen
            assertTrue("$hz Hz: the canvas had the pen's hovers", canvas.hovers > hovers + 10)
        }
    }

    @Test
    fun a_thumb_taken_back_for_a_moment_and_reported_again_carries_its_drag_on() {
        show()
        for (hz in listOf(90, 30)) {
            // on its way down from past the top: the thumb 44 below the finger (it held at the top end meanwhile)
            check("$hz Hz, taken back at 480 ms", drag(hz, takenAt = 480))
            // and in the slow way back up
            check("$hz Hz, taken back at 800 ms", drag(hz, takenAt = 800, blackout = 70))
        }
        // its panel stayed up through it
        assertTrue(panelSaid.isNotEmpty() && "hide" !in panelSaid)
    }

    @Test
    fun a_new_touch_after_a_lift_or_long_after_one_taken_back_lands_as_ever() {
        show()
        value = 0.5f
        compose.waitForIdle()
        val low = 1f - (145f - 13f) / TRAVEL
        // a tap 60 below the thumb's middle: the thumb goes there as it lands
        tap(50_000L, Offset(20f, 145f))
        assertEquals(low, value, 1e-3f)
        // lifted, then a touch 30 ms later 60 above: it lands there (only a touch taken back carries on)
        tap(50_090L, Offset(20f, 85f))
        assertEquals(0.5f, value, 1e-3f)
        // taken back on the thumb, then a touch 300 ms later 60 below: too late to be that finger, it lands there
        downTime = 51_000L
        send(thumb(MotionEvent.ACTION_DOWN, listOf(51_000L to Offset(20f, 85f))))
        send(thumb(MotionEvent.ACTION_CANCEL, listOf(51_020L to Offset(20f, 85f))))
        tap(51_320L, Offset(20f, 145f))
        assertEquals(low, value, 1e-3f)
        // a finger 20 below the thumb's middle (within its reach: it stays) taken back, then the pen landing 30 ms
        // later 60 above the thumb: the pen's own touch, it lands there (carried on, it would have gone 80 up)
        downTime = 52_000L
        send(thumb(MotionEvent.ACTION_DOWN, listOf(52_000L to Offset(20f, 165f))))
        send(thumb(MotionEvent.ACTION_CANCEL, listOf(52_010L to Offset(20f, 165f))))
        tap(52_040L, Offset(20f, 85f), pen = true)
        assertEquals(0.5f, value, 1e-3f)
    }

    /** A quick tap at [at] (the slider's own points), [time] on the input clock, by a finger or the [pen]. */
    private fun tap(time: Long, at: Offset, pen: Boolean = false) {
        downTime = time
        send(thumb(MotionEvent.ACTION_DOWN, listOf(time to at), pen))
        send(thumb(MotionEvent.ACTION_UP, listOf((time + 60) to at), pen))
    }

    private companion object {
        const val HEIGHT = 170
        /** The thumb's travel: the track less the thumb and its insets. */
        const val TRAVEL = 170f - 18f - 8f
        const val SLOP = 5f
        const val SAMPLE_MS = 4L
        /** A drag replayed longer than this (milliseconds) has hung: each takes well under a second. */
        const val DRAG_LONGEST_MS = 60_000L
        const val DRAG_MS = 1050L
        const val THUMB_DEVICE = 4
        const val PEN_DEVICE = 7
        val HOVERS = setOf(MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE, MotionEvent.ACTION_HOVER_EXIT)
    }
}
