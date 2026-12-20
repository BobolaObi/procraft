package io.github.artcraftandroid.procraft.canvas

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** GitHub #623 ("the brush cursor keeps disappearing often"). */
class HoverStaysTest {
    @Test
    fun aFingersGestureEndingLeavesThePenHeldAboveTheGlassItsCursor() {
        assertTrue(hoverStays(hovering = true, touchHovers = false, since = 8))
        // a stroke's outline goes with the stroke
        assertFalse(hoverStays(hovering = false, touchHovers = false, since = 8))
        // a pen touching at no pressure lifted: its hover was the touch's, and is over
        assertFalse(hoverStays(hovering = true, touchHovers = true, since = 8))
        // a hover the system said nothing of for a while may have ended unheard
        assertFalse(hoverStays(hovering = true, touchHovers = false, since = 900))
    }

    @Test
    fun aPointerStoppingPartWayThroughTheFadeIsShownUntilItIsWhole() {
        assertTrue(hoverFadesOn(0f, 0f, still = 0))
        assertTrue(hoverFadesOn(1f, 0.5f, still = CURSOR_FADE_STEPS - 1))
        assertFalse(hoverFadesOn(1f, 1f, still = 0))
        // one high above the glass never shows whole: not shown again for ever
        assertFalse(hoverFadesOn(0.4f, 0.4f, still = CURSOR_FADE_STEPS))
    }
}
