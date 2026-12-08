package io.github.artcraftandroid.procraft.ui

import androidx.compose.ui.graphics.Color
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs

class ModesInkTest {
    /** A colour's grey (0..255), as the eye weighs its red, green and blue. */
    private fun grey(c: Color): Float = (0.299f * c.red + 0.587f * c.green + 0.114f * c.blue) * 255f

    @After
    fun dark() {
        Pc.light = false
    }

    @Test
    fun aKindNotChosenShowsOnItsTrackInEitherLook() {
        for (light in listOf(false, true)) {
            Pc.light = light
            // QuickShape's kinds and Layer / Pencil: the ones not chosen on the track itself
            val idle = abs(grey(modesInk(chosen = false)) - grey(ModesFill))
            assertTrue("light $light: $idle", idle >= 100f)
            // the chosen one white on the blue
            assertEquals(Color.White, modesInk(chosen = true))
        }
        // as measured: white on the dark look's #7b7b7b track; #3b3b3b on the light look's white
        // one (white there, as it was, showed nothing at all)
        Pc.light = false
        assertEquals(Color.White, modesInk(chosen = false))
        assertEquals(123f, grey(ModesFill), 0.5f)
        Pc.light = true
        assertEquals(59f, grey(modesInk(chosen = false)), 0.5f)
        assertEquals(255f, grey(ModesFill), 0.5f)
        assertEquals(0f, abs(grey(Color.White) - grey(ModesFill)), 0.5f)
    }
}
