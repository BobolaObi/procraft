package io.github.artcraftandroid.procraftpocket

import android.view.WindowManager
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.math.abs

/** What the 12-11 S25 check (a 525 x 1138 phone) showed wrong, each held to what it replaced. */
class PocketMeasured32bTest {
    private val dir = "src/main/java/io/github/artcraftandroid/procraftpocket"

    @Test
    fun quickMenuWordsAreSetSmallerToFitNotCutOff() {
        // short words keep 15
        assertEquals(15f, quickLabelSize(60.dp), 0f)
        assertEquals(15f, quickLabelSize(90.dp), 0f)
        // "Flip horizontally" read 110 across at 15 on the S25 and was cut off at the capsule's ends
        val size = quickLabelSize(110.dp)
        assertTrue(size < 15f)
        assertEquals(90f, 110f * size / 15f, 0.01f)
        // what fits stays inside the 100-wide capsule with room at both ends
        for (w in listOf(91, 120, 160)) assertTrue(w * quickLabelSize(w.dp) / 15f <= QuickMenuSize.LabelMostWidth.value + 0.01f)
        for (w in listOf(91, 120)) assertTrue(w * quickLabelSize(w.dp) / 15f <= QuickMenuSize.LabelWidth.value + 0.01f)
        assertTrue(QuickMenuSize.LabelWidth < QuickMenuSize.Button)
        assertTrue(File("$dir/PocketQuickMenu.kt").readText().contains("Text(label, color = ink, fontSize = size.sp"))
    }

    @Test
    fun aStopsColoursStandOverTheStopOnAnyPhone() {
        // as measured on the 390 phone: the stop at 99.7, the popover flush left, the arrow over the stop
        assertEquals(0f, stopPopoverX(99.7.dp, 390.dp).value, 0.01f)
        assertEquals(99.7f, popArrowX(99.7.dp - stopPopoverX(99.7.dp, 390.dp)).value, 0.01f)
        // on the S25 a stop at 360 had the arrow at 220, 140 short of it (the popover was always at 0)
        val left = stopPopoverX(360.dp, 525.dp)
        assertEquals(230f, left.value, 0.01f)
        assertEquals(360f, (left + popArrowX(360.dp - left)).value, 0.01f)
        // every stop clear of the corners (38 from either side), on both phones: the arrow's tip on it, the popover on the screen
        for (screen in listOf(390, 525)) {
            var x = 38
            while (x <= screen - 38) {
                val l = stopPopoverX(x.dp, screen.dp)
                assertTrue(l.value >= 0f && (l + AdjustSize.PopWidth).value <= screen + 0.01f)
                val tip = (l + popArrowX(x.dp - l)).value
                assertTrue("stop $x on $screen: tip $tip", abs(tip - x) <= 0.01f)
                x += 7
            }
        }
        // the popover it opens, its arrow where that says
        val stop = File("$dir/PocketAdjust.kt").readText().substringAfter("private fun StopColours(").substringBefore("\n}\n")
        assertTrue(stop.contains("ColoursPopover(left, top, AdjustSize.PopHeight, popArrowX(stopX - left), ColourWheelSide.ABOVE, onClose)"))
    }

    @Test
    fun theGradientNameKeepsTheWindowStillAndTheLibraryShowsTheNewName() {
        // the window was panned by the keyboard and the card rose as well: it stood ~330 too high
        val pan = WindowManager.LayoutParams.SOFT_INPUT_STATE_HIDDEN or WindowManager.LayoutParams.SOFT_INPUT_ADJUST_PAN
        assertEquals(WindowManager.LayoutParams.SOFT_INPUT_STATE_HIDDEN or WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE, stillSoftInput(pan))
        assertEquals(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE, stillSoftInput(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_UNSPECIFIED))
        val adjust = File("$dir/PocketAdjust.kt").readText()
        assertTrue(adjust.contains("}.keepWindowStill(),"))
        // a caret only, no drag handle
        assertTrue(adjust.contains("LocalTextSelectionColors provides TextSelectionColors(Color.Transparent, c.accent.copy(alpha = 0.4f))"))
        // the renamed gradient read "Gradient" in the library until it was opened again
        assertTrue(adjust.contains("if (editing) { editing = false; colouring = null; made++ } else done()"))
        // the card's rise over the keyboard is unchanged: 22.6 over its top
        assertEquals(1138f - 457f - 22.6f - AdjustSize.LibraryHeight.value, gradientCardTop(900.dp, 1138.dp, 457.dp).value, 0.01f)
    }

    @Test
    fun theHexKeypadFloatsOverTheValuePageWhereMeasured() {
        val k = HexKeypadSize
        // 24-281 x 462-801 on the phone: 8 in from the cards (16 in) and 71 under the first card's top (391)
        assertEquals(24f, 16f + k.X.value, 0.01f)
        assertEquals(462f, 391f + k.Y.value, 0.01f)
        assertEquals(257f, k.Width.value, 0f)
        assertEquals(339f, k.Height.value, 0f)
        // the keys 33-272 x 472-792: three 77s and two gaps of 4 from 9 in, six 50s and five gaps from 10 down
        assertEquals(33f, 24f + k.KeysX.value, 0.01f)
        assertEquals(272f, 24f + k.KeysX.value + 77f * 3 + 4f * 2, 0.01f)
        assertEquals(792f, 462f + k.KeysY.value + 50f * HEX_KEY_ROWS + 4f * (HEX_KEY_ROWS - 1), 0.01f)
        assertTrue(281f - 272f >= 9f - 0.01f && 801f - 792f >= 9f - 0.01f)
        val colours = File("$dir/PocketColours.kt").readText()
        // it was laid in the page's scrolling column, under History, where only its keys' tops showed
        assertTrue(colours.contains("Popup(offset = at, properties = PopupProperties(focusable = false, clippingEnabled = false))"))
        assertFalse(colours.contains("Spacer(Modifier.height(8.dp))\n            HexKeypad"))
    }

    @Test
    fun onlyAPluginsColourHasABrightnessSliderUnderTheDisc() {
        val with = File(dir).walk().filter { it.extension == "kt" && it.readText().contains("brightnessSlider = true") }.map { it.name }.toList()
        assertEquals(listOf("PocketPluginColour.kt"), with)
        val colours = File("$dir/PocketColours.kt").readText()
        // the Colours sheet, a gradient stop's and the onion skins' as they were
        assertTrue(colours.contains("pickSwatch: (Int) -> Unit, brightnessSlider: Boolean = false,"))
        // its hue and saturation stay as they are, down to black too
        assertTrue(colours.contains("ColourLine(v, stops, PERCENT_STEP, false, Modifier.padding(top = BrightnessUnderDisc - ValueSize.LineTouch)) { pick(h, s, it) }"))
        // the popover is taller by as much, so the disc is no smaller but on a screen too short for both
        assertEquals(AdjustSize.PopTabsTop.value, AdjustSize.PopDiscTop.value + AdjustSize.PopDisc.value + 6.3f, 0.01f)
        assertEquals(40f, BrightnessUnderDisc.value, 0f)
        assertTrue(File("$dir/PocketPluginColour.kt").readText().contains("(s.PopHeight + BrightnessUnderDisc).coerceAtMost("))
    }

    @Test
    fun theStudiosSwitchEndsWhereThePhonesDoes() {
        // ink 301-363.7 on the phone; ours ended at 378 (the row's 282)
        assertEquals(364f, (PocketSize.StudioPaneX + PocketSize.StudioSectionX + PocketSize.StudioToggleWidth).value, 0.01f)
        assertEquals(282f, PocketSize.StudioRowWidth.value, 0f)
        assertTrue(File("$dir/PocketBrushes.kt").readText().contains(".width(stretched(PocketSize.StudioToggleWidth, LocalWidthExtra.current)).height(PocketSize.RowHeight)"))
    }
}
