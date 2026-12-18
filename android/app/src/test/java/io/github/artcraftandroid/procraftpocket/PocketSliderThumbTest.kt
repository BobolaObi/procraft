package io.github.artcraftandroid.procraftpocket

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
import io.github.artcraftandroid.procraft.ui.ActivityKnown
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
 * Discord (the full interface's size slider under a thumb, the pen in the other hand), Pocket's side sliders the
 * same way ([pocketSliderDrag]): a thumb's drag replayed at 90 Hz and 30 Hz, past the top end, to the bottom end and
 * back; alone, with the pen held over the canvas between its moves (Compose called the touch off at each, and each
 * piece fell short of the slop: the thumb never moved), and taken back for a moment and reported again (the slop
 * waited out again). Each way the thumb follows as one unbroken drag would, within half a point.
 *
 * The screen is 320 by 470 pixels, a pixel a point; the slider 37 by 112 at (10, 100), 37 of it its thumb and padding.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class PocketSliderThumbTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private var value by mutableFloatStateOf(0.5f)
    private val dragSaid = mutableListOf<Boolean>()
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

    private val aside = PenHoversAside()

    /** The core's rule for a touch carrying on one taken back (`side_slider.rs`), as numbers. */
    private val carriesOn = { seconds: Double, apart: Float -> seconds.isFinite() && seconds in 0.0..0.25 && abs(apart) <= 30.0 + 2000.0 * seconds }

    private fun show() {
        val carry = PocketSliderCarry()
        compose.setContent {
            Box(Modifier.fillMaxSize()) {
                AndroidView(factory = { TestCanvas(it).also { v -> canvas = v } }, modifier = Modifier.fillMaxSize())
                Box(
                    Modifier.offset(10.dp, 100.dp).size(37.dp, HEIGHT.dp)
                        .onGloballyPositioned { sliderAt = it.positionInWindow() }
                        .pocketSliderDrag("size", ENDS.dp, { value }, { dragSaid += it }, { value = it }, carry, carriesOn),
                )
            }
        }
        compose.waitForIdle()
    }

    /** [e] into the window as the system gives it, then through PocketActivity's own way with it. */
    private fun send(e: MotionEvent) {
        val root = compose.activity.window.decorView
        compose.runOnUiThread {
            if (e.actionMasked in HOVERS) {
                if (aside.takes(e)) PenHoversAside.hoverOn(canvas, e) else root.dispatchGenericMotionEvent(e)
            } else {
                root.dispatchTouchEvent(e)
                aside.touched(e, canvas.holds)
            }
        }
        e.recycle()
        shadowOf(Looper.getMainLooper()).idle()
    }

    private var downTime = 0L
    private var clock = 10_000L

    private fun thumb(action: Int, samples: List<Pair<Long, Offset>>): MotionEvent {
        val props = arrayOf(MotionEvent.PointerProperties().apply { id = 0; toolType = MotionEvent.TOOL_TYPE_FINGER })
        fun coords(at: Offset) = arrayOf(
            MotionEvent.PointerCoords().apply {
                x = sliderAt.x + at.x
                y = sliderAt.y + at.y
                pressure = 0.4f
                size = 0.35f
                touchMajor = 62f
                touchMinor = 46f
            },
        )
        val (t0, p0) = samples.first()
        val e = MotionEvent.obtain(downTime, t0, action, 1, props, coords(p0), 0, 0, 1f, 1f, 4, 0, android.view.InputDevice.SOURCE_TOUCHSCREEN, 0)
        for ((t, p) in samples.drop(1)) e.addBatch(t, coords(p), 0)
        return e
    }

    private fun penHover(action: Int, time: Long): MotionEvent {
        val props = arrayOf(MotionEvent.PointerProperties().apply { id = 0; toolType = MotionEvent.TOOL_TYPE_STYLUS })
        val coords = arrayOf(MotionEvent.PointerCoords().apply { x = 250f + (time % 40) / 4f; y = 300f; pressure = 0f })
        val source = android.view.InputDevice.SOURCE_STYLUS or android.view.InputDevice.SOURCE_TOUCHSCREEN
        return MotionEvent.obtain(time, time, action, 1, props, coords, 0, 0, 1f, 1f, 7, 0, source, 0)
    }

    /** The thumb [t] ms in (the slider's own points): from its middle up 80 (24 past the top) in 300 ms, down 130 in 300, up 40 in 350. */
    private fun thumbAt(t: Long): Offset {
        fun ease(f: Double) = 0.5 - 0.5 * kotlin.math.cos(Math.PI * f.coerceIn(0.0, 1.0))
        val y = when {
            t <= 300 -> 56.0 - 80.0 * ease(t / 300.0)
            t <= 600 -> -24.0 + 130.0 * ease((t - 300) / 300.0)
            else -> 106.0 - 40.0 * ease((t - 600) / 350.0)
        }
        return Offset((14.0 + 3.0 * kotlin.math.sin(t / 60.0)).toFloat(), y.toFloat())
    }

    private data class Done(val step: Float, val fingerStep: Float, val apart: Float)

    private fun drag(hz: Int, pen: Boolean = false, takenAt: Long? = null, blackout: Long = 40): Done {
        value = 0.5f
        compose.waitForIdle()
        val frame = 1000.0 / hz
        val start = clock
        clock += DRAG_MS + 2_000
        downTime = start
        val landY = thumbAt(0).y
        // one unbroken drag: nothing until the finger has gone the slop, then 1:1 from there (the slop lost), held
        // at the ends
        var anchor: Float? = null
        fun ideal(at: Offset): Float {
            val dy = at.y - landY
            if (anchor == null && abs(dy) > SLOP) anchor = Math.copySign(SLOP, dy)
            val a = anchor ?: return 0.5f
            return (0.5f - (dy - a) / SPAN).coerceIn(0f, 1f)
        }
        var step = 0f
        var fingerStep = 0f
        var apart = 0f
        var was = value
        var fingerWas = thumbAt(0)
        fun heldAgainst(at: Offset) {
            val want = ideal(at)
            step = maxOf(step, abs(value - was) * SPAN)
            fingerStep = maxOf(fingerStep, abs(at.y - fingerWas.y))
            apart = maxOf(apart, abs(value - want) * SPAN)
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
            "Pocket side slider, $name: the thumb's largest step at one move %.1f pt (the finger's %.1f), at most %.2f pt from one unbroken drag"
                .format(done.step, done.fingerStep, done.apart),
        )
        assertTrue("$name: ${done.apart} pt from one unbroken drag", done.apart <= 0.5f)
        assertTrue("$name: a step of ${done.step} pt where the finger went ${done.fingerStep}", done.step <= done.fingerStep + 0.5f)
    }

    @Test
    fun a_thumb_s_drag_follows_it_alone_with_the_pen_over_the_canvas_and_taken_back_for_a_moment() {
        show()
        for (hz in listOf(90, 30)) {
            check("$hz Hz", drag(hz))
            val hovers = canvas.hovers
            check("$hz Hz, the pen hovering", drag(hz, pen = true))
            assertTrue("$hz Hz: the canvas had the pen's hovers", canvas.hovers > hovers + 10)
            check("$hz Hz, taken back at 420 ms", drag(hz, takenAt = 420))
        }
        // the card came with each drag and went with it
        assertEquals(false, dragSaid.last())
    }

    private companion object {
        const val HEIGHT = 112
        const val ENDS = 37
        const val SPAN = 112f - 37f
        /** [SideSliderSlop]. */
        const val SLOP = 10f
        const val SAMPLE_MS = 4L
        /** A drag replayed longer than this (milliseconds) has hung: each takes well under a second. */
        const val DRAG_LONGEST_MS = 60_000L
        const val DRAG_MS = 950L
        val HOVERS = setOf(MotionEvent.ACTION_HOVER_ENTER, MotionEvent.ACTION_HOVER_MOVE, MotionEvent.ACTION_HOVER_EXIT)
    }
}
