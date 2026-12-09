package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.Adjustment
import io.github.artcraftandroid.procraft.core.GlitchKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The adjustments' bars and cards, as measured on a 390 × 844-pt phone. */
class PocketAdjustTest {
    private fun near(what: String, want: Float, got: Dp, within: Float = 0.75f) = assertEquals(what, want, got.value, within)
    private val w = 390.dp
    private val h = 844.dp
    private fun card(a: Adjustment) = adjustCard(a)!!
    private fun frame(a: Adjustment) = cardFrame(w, h, card(a).height)

    @Test
    fun theCardsSitAsMeasured() {
        // each card's top edge (its foot 8 above the screen's), then its kinds and rows
        val tops = mapOf(
            Adjustment.HSB to 527.5f, Adjustment.COLOR_BALANCE to 477.5f, Adjustment.CURVES to 485.5f, Adjustment.GLITCH to 402.5f,
            Adjustment.LIQUIFY to 337.5f, Adjustment.BLOOM to 521.5f, Adjustment.CHROMATIC_ABERRATION to 531.5f, Adjustment.NOISE to 333.5f,
            Adjustment.PERSPECTIVE_BLUR to 680.5f, Adjustment.HALFTONE to 671.5f,
        )
        for ((a, top) in tops) {
            val f = frame(a)
            near("$a top", top, f.y)
            near("$a foot", 836f, f.y + f.height)
            near("$a x", 8f, f.x)
            near("$a width", 374f, f.width)
        }
        val kinds = mapOf(
            Adjustment.COLOR_BALANCE to 544.3f, Adjustment.CURVES to 751.7f, Adjustment.GLITCH to 485f, Adjustment.CHROMATIC_ABERRATION to 617.3f,
            Adjustment.NOISE to 419.7f, Adjustment.PERSPECTIVE_BLUR to 747.7f, Adjustment.HALFTONE to 753.7f,
        )
        for ((a, y) in kinds) near("$a kinds", y, frame(a).y + card(a).kindsTop!!)
        val rows = mapOf(
            Adjustment.HSB to 598.3f, Adjustment.COLOR_BALANCE to 594.3f, Adjustment.GLITCH to 534.5f, Adjustment.LIQUIFY to 473.7f,
            Adjustment.BLOOM to 604f, Adjustment.CHROMATIC_ABERRATION to 667.3f, Adjustment.NOISE to 469.7f,
        )
        for ((a, y) in rows) near("$a rows", y, frame(a).y + card(a).rowsTop!!)
        // the kinds' rows follow them 50 under
        for (a in listOf(Adjustment.COLOR_BALANCE, Adjustment.GLITCH, Adjustment.CHROMATIC_ABERRATION, Adjustment.NOISE)) {
            near("$a kinds to rows", AdjustSize.KindsToRows.value, card(a).rowsTop!! - card(a).kindsTop!!, 0.6f)
        }
        assertNull("the blurs have the bar alone", adjustCard(Adjustment.GAUSSIAN_BLUR))
        assertNull(adjustCard(Adjustment.CLONE))
    }

    @Test
    fun theCardHeaderSitsAsMeasured() {
        val f = frame(Adjustment.GLITCH)
        // title and hint baselines 442.3 and 460.3, 34 in; Done a 42 disc 418-460, its right at 366.7
        near("title baseline", 442.3f, f.y + AdjustSize.TitleBaseline, 0.5f)
        near("hint baseline", 460.3f, f.y + AdjustSize.SubtitleBaseline, 0.5f)
        near("title x", 34f, f.x + AdjustSize.TitleX, 0.5f)
        near("done top", 418f, f.y + CardSize.HeadTop, 0.6f)
        near("done", 42f, CardSize.HeadButton, 0.5f)
        near("done right", 366.7f, f.x + f.width - CardSize.HeadDoneEnd, 0.5f)
        // alone (no hint): HSB's 571, Color Balance's 521
        near("HSB title", 571f, frame(Adjustment.HSB).y + AdjustSize.TitleBaselineAlone, 0.5f)
        near("balance title", 521f, frame(Adjustment.COLOR_BALANCE).y + AdjustSize.TitleBaselineAlone, 0.5f)
        assertFalse(card(Adjustment.HSB).subtitle)
        assertTrue(card(Adjustment.GLITCH).subtitle)
    }

    @Test
    fun theKindsAndRowsSitAsMeasured() {
        val f = frame(Adjustment.GLITCH)
        // the kinds' track 23-367, 38.4 tall; of four, the chosen capsule 25.3-106.7 and 34.3 tall
        near("kinds x", 23f, f.x + AdjustSize.KindsInset, 0.5f)
        near("kinds right", 367f, f.x + f.width - AdjustSize.KindsInset, 0.5f)
        near("kinds", 38.4f, AdjustSize.KindsHeight, 0.3f)
        val part = (f.width - AdjustSize.KindsInset * 2) / 4
        near("capsule x", 25.3f, f.x + AdjustSize.KindsInset + AdjustSize.KindsPadX, 0.3f)
        near("capsule width", 81.4f, part - AdjustSize.KindsPadX * 2, 0.5f)
        near("capsule height", 34.3f, AdjustSize.KindsHeight - AdjustSize.KindsPad * 2, 0.3f)
        // a row's slider: the track's middle 574.2 in the first glitch row, the names' baseline 623.3 in Color Balance's
        near("track", 574.2f, f.y + card(Adjustment.GLITCH).rowsTop!! + GuideSize.TrackMid, 0.5f)
        val b = frame(Adjustment.COLOR_BALANCE)
        near("label baseline", 623.3f, b.y + card(Adjustment.COLOR_BALANCE).rowsTop!! + AdjustSize.LabelBaseline, 0.5f)
        near("track x", 38.7f, f.x + GuideSize.RowsInset + GuideSize.TrackStart, 0.5f)
        // Noise: three sliders, Additive (to 701.7), then Single / Multi from 705.7 to 790
        val n = frame(Adjustment.NOISE)
        val switchEnd = n.y + card(Adjustment.NOISE).rowsTop!! + GuideSize.RowPitch * 3 + AdjustSize.SwitchRow
        near("additive foot", 701.7f, switchEnd, 0.6f)
        near("list top", 705.7f, switchEnd + AdjustSize.ListGap, 0.6f)
        near("list foot", 790f, switchEnd + AdjustSize.ListGap + AdjustSize.ListRow * 2, 0.6f)
    }

    @Test
    fun liquifyAndCurvesSitAsMeasured() {
        val f = frame(Adjustment.LIQUIFY)
        // its way 23-247 and Reset 249-367, 420-462
        near("way x", 23f, f.x + GuideSize.RowsInset, 0.5f)
        near("way right", 247f, f.x + GuideSize.RowsInset + AdjustSize.LiquifyWayWidth, 0.5f)
        near("reset x", 249f, f.x + AdjustSize.LiquifyResetX, 0.5f)
        near("reset right", 367f, f.x + AdjustSize.LiquifyResetX + AdjustSize.LiquifyResetWidth, 0.5f)
        near("buttons top", 420f, f.y + AdjustSize.LiquifyButtonsTop, 0.6f)
        near("buttons foot", 462f, f.y + AdjustSize.LiquifyButtonsTop + AdjustSize.LiquifyButtonHeight, 0.6f)
        // Liquify Mode: the card from 377.5, rows from 451, the eighth at 746
        val m = cardFrame(w, h, AdjustSize.ModesHeight)
        near("modes top", 377.5f, m.y, 0.6f)
        near("modes rows", 451f, m.y + AdjustSize.ModesTop, 0.6f)
        near("last mode", 746f, m.y + AdjustSize.ModesTop + AdjustSize.ModeRow * 7, 0.6f)
        near("mode label", 95f, m.x + GuideSize.RowsInset + AdjustSize.ModeLabelX, 0.6f)
        assertEquals(8, LIQUIFY_WAYS.size)
        // Curves: the graph 23.3-366.7 x 561.7-734, its kinds Gamma, Red, Green, Blue
        val c = frame(Adjustment.CURVES)
        near("graph top", 561.7f, c.y + AdjustSize.GraphTop, 0.5f)
        near("graph foot", 734f, c.y + AdjustSize.GraphTop + AdjustSize.GraphHeight, 0.6f)
        near("graph x", 23.3f, c.x + GuideSize.RowsInset, 0.5f)
        assertEquals(listOf("Gamma", "Red", "Green", "Blue"), adjustKinds(Adjustment.CURVES))
        assertEquals(5, adjustKinds(Adjustment.CURVES, 5).size)
    }

    @Test
    fun theBarSitsAsMeasured() {
        val f = cardBarFrame(w, h)
        // 36-354 x 751-816; title baseline 785 (788.3 alone), hint 800.3; Done 37.6 centred (329.5, 783.5)
        near("bar top", 751f, f.y)
        near("bar foot", 816f, f.y + f.height)
        near("title baseline", 785f, f.y + AdjustSize.BarTitleBaseline, 0.5f)
        near("alone", 788.3f, f.y + AdjustSize.BarTitleBaselineAlone, 0.5f)
        near("hint baseline", 800.3f, f.y + AdjustSize.BarSubtitleBaseline, 0.5f)
        near("done centre x", 329.5f, f.x + f.width - AdjustSize.BarDoneCentreEnd, 0.5f)
        near("done", 37.6f, AdjustSize.BarDone, 0.4f)
        near("done centre y", 783.5f, f.y + f.height / 2, 0.5f)
        // which open as the bar, and which of those pull up
        for (a in listOf(Adjustment.GAUSSIAN_BLUR, Adjustment.MOTION_BLUR, Adjustment.SHARPEN, Adjustment.CLONE)) {
            assertTrue(adjustStartsAsBar(a))
            assertFalse("$a has no grabber", adjustPullsUp(a))
        }
        for (a in listOf(Adjustment.GLITCH, Adjustment.LIQUIFY, Adjustment.BLOOM, Adjustment.CHROMATIC_ABERRATION, Adjustment.NOISE)) assertTrue("$a pulls up", adjustPullsUp(a))
        for (a in listOf(Adjustment.HSB, Adjustment.COLOR_BALANCE, Adjustment.CURVES, Adjustment.PERSPECTIVE_BLUR, Adjustment.HALFTONE)) assertFalse("$a opens as its card", adjustStartsAsBar(a))
        assertNull("Liquify's bar has its name alone", adjustSubtitle(Adjustment.LIQUIFY))
    }

    @Test
    fun theGradientLibrarySitsAsMeasured() {
        // the card 16-374 x 657-822; Add 274 and Done 322 (40 across) from 671; the strip 28-362 x 726-807
        val top = h - AdjustSize.LibraryBottom - AdjustSize.LibraryHeight
        near("library top", 657f, top, 0.5f)
        near("library right", 374f, AdjustSize.LibraryInset + AdjustSize.LibraryWidth, 0.5f)
        near("add x", 274f, AdjustSize.LibraryInset + AdjustSize.LibraryAddX, 0.5f)
        near("done x", 322f, AdjustSize.LibraryInset + AdjustSize.LibraryDoneX, 0.5f)
        near("buttons top", 671f, top + AdjustSize.LibraryButtonTop, 0.5f)
        near("strip x", 28f, AdjustSize.LibraryInset + AdjustSize.StripX, 0.5f)
        near("strip right", 362f, AdjustSize.LibraryInset + AdjustSize.StripX + AdjustSize.StripWidth, 0.5f)
        near("strip top", 726f, top + AdjustSize.StripTop, 0.5f)
        near("strip foot", 807f, top + AdjustSize.StripTop + AdjustSize.StripHeight, 0.5f)
        // the chosen card centred, 132-258 x 729-801.5; the others 63 tall from 739
        val chosenX = AdjustSize.LibraryInset + AdjustSize.StripX + (AdjustSize.StripWidth - AdjustSize.Chosen.width.dp) / 2
        near("chosen x", 132f, chosenX, 0.5f)
        near("chosen top", 729f, top + AdjustSize.StripTop + AdjustSize.GradientFoot - AdjustSize.Chosen.height.dp, 0.5f)
        near("other top", 739f, top + AdjustSize.StripTop + AdjustSize.GradientFoot - AdjustSize.Other.height.dp, 0.6f)
    }

    @Test
    fun valuesReadAsMeasured() {
        // glitch's starting values as shown: Max, 9%, Max; Diverge's shifts both ways
        assertEquals("Max", percentText(1f))
        assertEquals("9%", percentText(0.09f))
        assertEquals("None", percentText(0f))
        assertEquals("-50%", signedPercentText(-0.5f))
        assertEquals("98%", signedPercentText(0.98f))
        assertEquals("None", signedPercentText(0f))
        assertEquals(listOf("Red shift", "Green shift", "Blue shift", "Zoom"), glitchRows(GlitchKind.DIVERGE))
        assertEquals(listOf("Artifact", "Wave", "Signal", "Diverge"), adjustKinds(Adjustment.GLITCH))
        assertEquals(listOf("Shadows", "Midtones", "Highlights"), adjustKinds(Adjustment.COLOR_BALANCE))
        assertEquals("Yellow" to "Blue", BALANCE_ROWS[0])
        assertEquals(listOf("Clouds", "Billows", "Ridges"), adjustKinds(Adjustment.NOISE))
        assertEquals(listOf("Full Color", "Screen Print", "Newspaper"), adjustKinds(Adjustment.HALFTONE))
    }

    @Test
    fun curvesHistogramCountsWhatShows() {
        // premultiplied pixels: a full blue (0, 119, 255), a half one, a clear one, a white one
        val px = byteArrayOf(0, 119, 255.toByte(), 255.toByte(), 0, 60, 128.toByte(), 128.toByte(), 0, 0, 0, 0, 255.toByte(), 255.toByte(), 255.toByte(), 255.toByte())
        val h = channelHistogram(px)
        assertEquals("every pixel is of the layer", 4, h.pixels)
        assertEquals("a clear pixel counts in none", 3, (0 until 256).sumOf { h.counts[it] })
        assertEquals(2, h.counts[0])
        assertEquals(1, h.counts[256 + 119])
        assertEquals(1, h.counts[256 + 60])
        assertEquals(2, h.counts[512 + 255])
        assertEquals(1, h.counts[512 + 128])
        // a layer holding each value once (an even share each) stands a sixteenth of the graph; the ends stand at none
        val even = ByteArray(256 * 4) { i -> if (i % 4 == 3) 255.toByte() else (i / 4).toByte() }
        val tall = histogramHeights(channelHistogram(even), 1)
        assertEquals(HISTOGRAM_EVEN, tall[128], 1e-6f)
        assertEquals(0f, tall[0], 0f)
        assertEquals(0f, tall[255], 0f)
        // a value most of the layer holds is no taller than the graph
        assertEquals(1f, histogramHeights(h, 1)[119], 0f)
        assertEquals(0f, histogramHeights(Histogram(IntArray(768), 0), 0)[9], 0f)
        // red, green and blue, in that order, along the graph's foot (734)
        assertEquals(listOf(0xFFFF0000L, 0xFF00FF00L, 0xFF0000FFL), HISTOGRAM_COLOURS.map { it.value.shr(32).toLong() })
        val c = frame(Adjustment.CURVES)
        near("histogram foot", 734f, c.y + AdjustSize.GraphTop + AdjustSize.GraphHeight, 0.6f)
    }

    @Test
    fun chromaticAberrationsPuckSitsInTheCanvasMiddle() {
        // its puck at (195, 422): the middle of the 390-pt square canvas shown at 227-617
        val s = 390f / 2048f
        val at = canvasMiddle(listOf(s, 0f, 0f, s, 0f, 227f), 2048, 2048)!!
        assertEquals(195f, at.x, 0.5f)
        assertEquals(422f, at.y, 0.5f)
        // turned a quarter: the middle goes with the view
        val turned = canvasMiddle(listOf(0f, 1f, -1f, 0f, 500f, 0f), 200, 100)!!
        assertEquals(450f, turned.x, 1e-4f)
        assertEquals(100f, turned.y, 1e-4f)
        assertNull("no view yet", canvasMiddle(emptyList(), 10, 10))
        near("puck", 45f, AdjustSize.Puck, 0.5f)
        assertEquals(listOf("Perspective", "Displace"), adjustKinds(Adjustment.CHROMATIC_ABERRATION))
    }
}
