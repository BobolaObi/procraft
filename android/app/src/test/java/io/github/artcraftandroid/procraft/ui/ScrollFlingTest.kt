package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.gestures.ScrollScope
import androidx.compose.runtime.MonotonicFrameClock
import io.github.artcraftandroid.procraft.core.ScrollSample
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs
import kotlin.math.exp
import kotlin.math.ln
import kotlin.math.max

/**
 * The lists' coasting ([ScrollFling]) let go at rest, or too slowly to coast: it ends at once, so the list is no longer
 * scrolling for the next frames, when a tap on it would only have stopped it. Run without a frame clock, a fling that
 * waited for a frame throws: one let go at rest must not wait, one let go moving still does. The core's rules (whether
 * a list let go coasts, and when a coast comes to rest) stand in here as the core has them (scroll.rs tests them):
 * the tests run without the core's library.
 */
class ScrollFlingTest {
    private val density = 2.625f

    /** Android's least fling, 50 dp a second, in pixels. */
    private val least = 50f * density

    private val list = object : ScrollScope {
        override fun scrollBy(pixels: Float) = pixels
    }

    private fun fling() = ScrollFling(density, least, flings, coastAt)

    @Test
    fun aListLetGoAtRestEndsWithoutWaitingForAFrame() {
        val left = runBlocking { with(fling()) { list.performFling(0f) } }
        assertEquals(0f, left, 0f)
        assertEquals(0f, runBlocking { with(fling()) { list.performFling(-0f) } }, 0f)
    }

    /**
     * A tap that stopped a coasting list, the finger trembling a pixel or two as it lifted (Compose's velocity tracker
     * reads 20 to 40 dp a second there), sets the list coasting no more, too slowly to see, for the next tap to stop
     * again (#582, #587): let go slower than the platform's least fling, it stays where it is at once.
     */
    @Test
    fun aListLetGoTooSlowlyToFlingStaysWithoutWaitingForAFrame() {
        for (dpPerSecond in listOf(10f, 30f, -45f, 49.9f)) {
            val left = runBlocking { with(fling()) { list.performFling(dpPerSecond * density) } }
            assertEquals("$dpPerSecond dp/s", 0f, left, 0f)
        }
    }

    @Test
    fun aListLetGoMovingStillCoastsFrameByFrame() {
        assertThrows(IllegalStateException::class.java) {
            runBlocking { with(fling()) { list.performFling(1000f) } }
        }
    }

    /**
     * Flicked at 3000 points a second, the list coasts frame by frame at 120 Hz and comes to rest as the core says, in
     * 2.5 s, where it is then (no jump), 10 points short of where the coast projects, with nothing left over; it ran
     * 4.35 s to a quarter of a point from there, every tap on it meanwhile only stopping it.
     */
    @Test
    fun aFlickedListComesToRestOnceTooSlowToSee() {
        var now = 0L
        val clock = object : MonotonicFrameClock {
            override suspend fun <R> withFrameNanos(onFrame: (Long) -> R): R {
                now += 8_333_333L
                return onFrame(now)
            }
        }
        val moves = mutableListOf<Float>()
        val scope = object : ScrollScope {
            override fun scrollBy(pixels: Float): Float {
                moves += pixels
                return pixels
            }
        }
        val left = runBlocking(clock) { with(fling()) { scope.performFling(3000f * density) } }
        val seconds = now / 1e9f
        val went = moves.sum() / density
        val projected = 3000f / (-1000f * ln(0.998f))
        assertEquals(0f, left, 0f)
        assertTrue("at rest after $seconds s", seconds in 2.4f..2.65f)
        assertEquals(projected - 10f, went, 0.1f)
        // the last frames creep under a point
        assertTrue("its last move ${moves.last() / density} pt", abs(moves.last()) / density < 0.25f)
    }

    internal companion object {
        /** A list at rest, points a second (the core's `LIST_REST_SPEED`). */
        const val REST = 20f

        /** The core's `scroll_flings`: faster than the least fling and than a list at rest (points a second). */
        val flings = { v: Float, least: Float -> v.isFinite() && abs(v) > max(least, REST) }

        /** The core's `scroll_coast_at`: 0.998 of the speed kept a millisecond, at rest under 20 points a second. */
        val coastAt = { v: Float, t: Float ->
            val rate = -1000f * ln(0.998f)
            val rests = ln(max(abs(v) / REST, 1f)) / rate
            val time = minOf(t, rests)
            val done = t >= rests
            ScrollSample(v * (1f - exp(-rate * time)) / rate, if (done) 0f else v * exp(-rate * time), done)
        }
    }
}
