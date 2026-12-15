package io.github.artcraftandroid.procraft.canvas

import io.github.artcraftandroid.procraft.canvas.CanvasViewModel.CursorShows
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * GitHub #588 (OnePlus Pad 3, 0.0.9: "Brush cursor not showing for any brush"): Brush cursor on,
 * its visibility as the app starts (Show while hovering), on a screen that never sensed a pen over
 * it, showed no outline while painting, ever. There it shows while painting, whatever the
 * visibility says; once a pen has hovered, the visibility counts.
 */
class CursorWantedTest {
    @Test
    fun aScreenThatNeverSensedAPenOverItShowsTheCursorWhilePainting() {
        for (shows in CursorShows.entries) {
            assertEquals("$shows, painting, no hover sensed", true, cursorWanted(shows, hovering = false, penHovers = false))
        }
    }

    @Test
    fun onceAPenHoveredTheVisibilitySaysWhenItShows() {
        // (painting, hovering) for each choice
        val want = mapOf(
            CursorShows.HOVERING to (false to true),
            CursorShows.PAINTING to (true to false),
            CursorShows.BOTH to (true to true),
        )
        for ((shows, both) in want) {
            assertEquals("$shows, painting", both.first, cursorWanted(shows, hovering = false, penHovers = true))
            assertEquals("$shows, hovering", both.second, cursorWanted(shows, hovering = true, penHovers = true))
            // a hover says the screen senses one: it is never shown hovering where hovering isn't chosen
            assertEquals("$shows, hovering, first", both.second, cursorWanted(shows, hovering = true, penHovers = false))
        }
    }
}
