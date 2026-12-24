package io.github.artcraftandroid.procraft.ui

import androidx.compose.animation.core.tween
import androidx.compose.runtime.MonotonicFrameClock
import androidx.compose.ui.geometry.Offset
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** What a switch moves goes there on its way ([SwitchedWay]); what is moved any other way is there at once. */
class SwitchedWayTest {
    /** Frames 50 ms apart, each telling [seen]. */
    private class Frames(private val seen: () -> Unit) : MonotonicFrameClock {
        private var at = 0L
        override suspend fun <R> withFrameNanos(onFrame: (Long) -> R): R {
            at += 50_000_000
            return onFrame(at).also { seen() }
        }
    }

    private val home = Offset(0f, 200f)
    private val moved = Offset(400f, 600f)

    @Test
    fun a_bar_a_switch_moves_shows_between_its_two_places_and_ends_exactly_there() {
        val way = SwitchedWay(false, home)
        way.aim(true, moved)
        assertEquals("it leaves from where it was", home, moved + way.shift)
        val seen = mutableListOf<Offset>()
        runBlocking(Dispatchers.Unconfined + Frames { seen += moved + way.shift }) { launch { way.go(tween(300)) } }
        val between = seen.filter { it.x > home.x && it.x < moved.x && it.y > home.y && it.y < moved.y }
        assertTrue("$seen", between.size >= 3)
        assertEquals(between.sortedBy { it.x }, between)
        assertFalse(way.moves)
        assertEquals(Offset.Zero, way.shift)
    }

    @Test
    fun a_bar_dragged_or_in_a_turned_window_is_there_at_once() {
        val way = SwitchedWay(true, home)
        way.aim(true, moved)
        assertFalse(way.moves)
        assertEquals(Offset.Zero, way.shift)
        way.aim(false, moved)
        assertFalse("a switch that moves nothing sets nothing out", way.moves)
    }

    @Test
    fun switched_back_on_its_way_it_goes_on_from_where_it_is() {
        val way = SwitchedWay(false, home)
        way.aim(true, moved)
        runBlocking(Dispatchers.Unconfined + Frames { if (way.t in 0.3f..0.9f) error("stop here") }) {
            runCatching { way.go(tween(300)) }
        }
        assertTrue(way.moves)
        val shown = moved + way.shift
        way.aim(false, home)
        assertEquals(shown.x, (home + way.shift).x, 0.01f)
        assertEquals(shown.y, (home + way.shift).y, 0.01f)
    }

    @Test
    fun a_window_a_switch_shows_or_hides_fades_and_one_closed_goes_at_once() {
        val fade = SwitchedFade("off", shows = false)
        fade.aim("on", shows = true)
        assertEquals(0f, fade.alpha)
        val seen = mutableListOf<Float>()
        runBlocking(Dispatchers.Unconfined + Frames { seen += fade.alpha }) { fade.go(tween(300)) }
        assertTrue("$seen", seen.count { it > 0.05f && it < 0.95f } >= 3)
        assertEquals(1f, fade.alpha)
        assertFalse(fade.moves)
        // closed by its own button: gone at once
        fade.aim("on", shows = false)
        assertEquals(0f, fade.alpha)
        assertFalse(fade.moves)
        // the switch off again while it shows: from how it is
        fade.aim("on", shows = true)
        fade.aim("off", shows = false)
        assertEquals(1f, fade.alpha)
        assertTrue(fade.moves)
    }
}
