package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathNode
import androidx.compose.ui.graphics.vector.VectorGroup
import androidx.compose.ui.graphics.vector.VectorPath
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.ToolKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

/** The phone's layout as measured on a 390 × 844-pt screen (safe area 47 pt at the top). */
class PocketLayoutTest {
    private fun near(what: String, want: Float, got: Dp, within: Float = 0.75f) =
        assertEquals(what, want, got.value, within)

    @Test
    fun theCollapsedClusterHoldsPaintAndMore() {
        val (w, h) = clusterSize(false)
        near("width", 96f, w)
        near("height", 48f, h)
        val slots = clusterSlots(false)
        assertEquals(listOf(ClusterButton.Paint, ClusterButton.More), slots.map { it.button })
        // Paint's disc centred at (48, 71) with the capsule at (24, 47.3)
        near("paint centre x", 48f, PocketSize.ClusterInset + slots[0].x + slots[0].size / 2)
        near("paint centre y", 71f, 47.3.dp + slots[0].y + slots[0].size / 2)
        // More's middle dot at 92
        near("more middle", 92f, PocketSize.ClusterInset + slots[1].x + slots[1].size / 2, 2f)
    }

    @Test
    fun theExpandedClusterHasTwoRowsOfFiveFiftyApart() {
        val (w, h) = clusterSize(true)
        near("width", 246f, w)
        near("height", 96f, h)
        val slots = clusterSlots(true)
        assertEquals(
            listOf("Paint", "Smudge", "Erase", "Layers", "Colour", "Gallery", "Actions", "Adjustments", "Selection", "Transform"),
            slots.map { it.button.name },
        )
        val top = slots.take(5)
        val bottom = slots.drop(5)
        listOf(26f, 76f, 126f, 176f, 226f).zip(top).forEach { (x, s) -> near("${s.button} x", x, PocketSize.ClusterInset + s.x) }
        listOf(24f, 74f, 124f, 174f, 224f).zip(bottom).forEach { (x, s) -> near("${s.button} x", x, PocketSize.ClusterInset + s.x) }
        top.forEach { near("${it.button} y", 49f, 47.3.dp + it.y) }
        bottom.forEach { near("${it.button} y", 96f, 47.3.dp + it.y) }
        slots.forEach { near("${it.button} size", 44f, it.size) }
        // the colour well's centre
        val well = top.last()
        near("well x", 248f, PocketSize.ClusterInset + well.x + well.size / 2)
        near("well y", 71f, 47.3.dp + well.y + well.size / 2)
    }

    @Test
    fun aButtonIsLitForItsToolOrOpenPanel() {
        assertTrue(lit(ClusterButton.Smudge, ToolKind.SMUDGE, null, true))
        assertFalse(lit(ClusterButton.Paint, ToolKind.SMUDGE, null, true))
        assertTrue(lit(ClusterButton.Layers, ToolKind.PAINT, Panel.Layers, true))
        assertFalse(lit(ClusterButton.Layers, ToolKind.PAINT, Panel.Colours, true))
        assertTrue(lit(ClusterButton.Paint, ToolKind.ERASE, null, false))
        assertEquals(ClusterButton.Erase, toolButton(ToolKind.ERASE))
    }

    @Test
    fun theSideSlidersStandCentredDownTheScreen() {
        val (a, b) = sideSliderTops(844.dp)
        near("size slider", 300f, a)
        near("second slider", 432f, b)
        near("width", 37f, PocketSize.SliderWidth)
        near("height", 112f, PocketSize.SliderHeight)
        near("x", 5f, PocketSize.SliderX)
    }

    @Test
    fun theGalleryIsTwoColumnsUprightAndThreeTurned() {
        val up = galleryGrid(390.dp, false)
        assertEquals(2, up.columns)
        near("cell", 177f, up.cell)
        near("first column", 16f, up.left)
        near("second column", 197f, up.left + up.pitch)
        near("thumbnail box", 108f, up.thumbBox)
        val turned = galleryGrid(844.dp, true, 47.dp)
        assertEquals(3, turned.columns)
        near("turned cell", 236f, turned.cell, 1f)
        near("turned first column", 63f, turned.left)
        near("turned pitch", 240f, turned.pitch, 1f)
        near("turned thumbnail box", 151f, turned.thumbBox)
    }

    @Test
    fun thumbnailsKeepTheirSidesInTheirBox() {
        val (w, h) = thumbnailFit(3000, 6518, 108.dp, 177.dp)
        near("upright width", 50f, w, 0.5f)
        near("upright height", 108f, h)
        val (w2, h2) = thumbnailFit(3600, 2532, 108.dp, 177.dp)
        near("wide width", 154f, w2, 0.6f)
        near("wide height", 108f, h2, 0.6f)
    }

    @Test
    fun sheetsStandAtTheirMeasuredHeights() {
        near("half", 388f, sheetTop(Detent.Half, 844.dp))
        near("full", 42f, sheetTop(Detent.Full, 844.dp, 47.dp))
        near("small tool sheet", 751f, sheetTop(Detent.Small, 844.dp))
    }

    @Test
    fun withGesturesSheetsStandAsMeasured() {
        // no buttons at the foot: as before, 8 pt above the foot unless full
        val half = sheetSpan(Detent.Half, 844.dp, 47.dp, 0.dp)
        near("half top", 388f, half.top)
        near("half foot", 836f, half.foot)
        near("half rows above", 0f, half.rowsAbove)
        val full = sheetSpan(Detent.Full, 844.dp, 47.dp, 0.dp)
        near("full top", 42f, full.top)
        near("full foot", 844f, full.foot)
        near("colours (533 tall)", 311f, sheetSpan(Detent.Half, 844.dp, 47.dp, 0.dp, 533.dp).top)
    }

    @Test
    fun sheetsStandOnTheButtonsAtAPhonesFoot() {
        // a 525 x 1138-pt phone with a 48-pt bar of buttons (back, home, recent) at its foot
        val buttons = 48.dp
        val colours = sheetSpan(Detent.Half, 1138.dp, 41.dp, buttons, 533.dp)
        near("colours top", 1138f - 48f - 533f, colours.top)
        near("colours foot: 8 over the buttons", 1138f - 48f - 8f, colours.foot)
        near("colours rows above", 0f, colours.rowsAbove)
        val small = sheetSpan(Detent.Small, 1138.dp, 41.dp, buttons)
        near("tool sheet keeps its 93-pt height over the buttons", 93f - 8f, small.foot - small.top)
        assertTrue("tool sheet clear of the buttons", small.foot <= 1138.dp - buttons)
        val half = sheetSpan(Detent.Half, 1138.dp, 41.dp, buttons)
        assertTrue("half sheet clear of the buttons", half.foot <= 1138.dp - buttons)
        val full = sheetSpan(Detent.Full, 1138.dp, 41.dp, buttons)
        near("full sheet still runs to the foot", 1138f, full.foot)
        near("its rows kept above the buttons", 48f, full.rowsAbove)
        near("full top as without buttons", 36f, full.top)
    }

    @Test
    fun theBrushLibraryOpensAtTheBrushInUse() {
        near("first set: no scroll", 0f, libraryScroll(0, PocketSize.SetPitch))
        near("second set: no scroll", 0f, libraryScroll(1, PocketSize.SetPitch))
        near("set 17: 16 rows down", 16f * 62f, libraryScroll(17, PocketSize.SetPitch))
        near("brush 12: 11 rows down", 11f * 72f, libraryScroll(12, PocketSize.BrushPitch))
    }

    @Test
    fun theBrushStudiosLeftColumnSitsAsMeasured() {
        // under a 47-pt safe area: the brush 44 × 61 at (8, 46), a second brush's place at 110, the first page at 196
        val top = 47.dp
        near("primary", 46f, top + PocketSize.StudioPrimaryTop)
        near("secondary", 110f, top + PocketSize.StudioSecondaryTop)
        near("pages", 196f, top + PocketSize.StudioRailTop)
        near("brush width", 44f, PocketSize.StudioBrushWidth)
        near("brush height", 61f, PocketSize.StudioBrushHeight)
        near("rail x", 8f, PocketSize.StudioRailX)
        near("pane", 379f, PocketSize.StudioPaneTop)
    }

    @Test
    fun aSwipeDownExpandsTheClusterAndUpCollapsesIt() {
        assertEquals(true, clusterSwipe(40f))
        assertEquals(false, clusterSwipe(-40f))
        assertEquals(null, clusterSwipe(3f))
        assertEquals(null, clusterSwipe(-3f))
    }

    @Test
    fun aTurnedPhonesPanelsAreCardsAtTheRight() {
        // 844 × 390 with 47-pt safe areas at the sides: Layers x 362-790, Colours x 545-790, from y 25
        val layers = landscapeCard(844.dp, 390.dp, 47.dp, 0.dp)
        near("layers left", 362f, layers.x, 1.5f)
        near("layers right", 790f, layers.x + layers.width, 1.5f)
        near("layers top", 25f, layers.y)
        near("layers bottom", 382f, layers.y + layers.height, 2f)
        val colours = landscapeCard(844.dp, 390.dp, 47.dp, 0.dp, PocketSize.ColourCardWidth)
        near("colours left", 545f, colours.x, 1.5f)
        near("colours right", 790f, colours.x + colours.width, 1.5f)
        // a tool sheet keeps its own height; a card never runs past the screen
        near("tool card", 93f, landscapeCard(844.dp, 390.dp, 47.dp, 0.dp, cardHeight = 93.dp).height)
        near("short screen", 200f - 33f, landscapeCard(400.dp, 200.dp, 0.dp, 0.dp, cardHeight = 500.dp).height)
        assertTrue("narrow screen", landscapeCard(300.dp, 200.dp, 0.dp, 0.dp).width <= 300.dp)
    }

    @Test
    fun theCopyAndPastePanelSitsAsMeasured() {
        // a 284 × 164 card centred on 390 × 844 (x 53-337, y 340-504); labels' tops at 417 and 477
        val left = (390.dp - PocketSize.CopyPasteWidth) / 2
        val top = (844.dp - PocketSize.CopyPasteHeight) / 2
        near("top", 340f, top, 2f)
        near("title x", 75f, left + PocketSize.CopyPasteTitleX, 1f)
        val labelTop = { b: CopyPasteButton -> top + copyPasteSpot(b).second - PocketSize.CopyPasteCell / 2 + 34.dp }
        near("Cut label", 417f, labelTop(CopyPasteButton.Cut), 1.5f)
        near("Copy All label", 477f, labelTop(CopyPasteButton.CopyAll), 1.5f)
        // the labels' centres: Cut 105, Copy 194.5, Paste 284.5; Copy All 105, Duplicate 194.5, Cut & Paste 284
        val centres = listOf(105f, 194.5f, 284.5f, 105f, 194.5f, 284f)
        CopyPasteButton.entries.forEachIndexed { i, b -> near(b.label, centres[i], left + copyPasteSpot(b).first, 1.5f) }
        assertEquals(listOf("Cut", "Copy", "Paste", "Copy All", "Duplicate", "Cut & Paste"), CopyPasteButton.entries.map { it.label })
    }

    @Test
    fun theEyedropperRingIsTheMeasuredSize() {
        // outer edge 81.5-218.5 across, a 15-pt band (82-97 and 203-218)
        near("outer", 137f, PocketSize.PickRingOuter, 1f)
        near("band", 15f, PocketSize.PickRingBand, 0.5f)
        near("inside", 107f, PocketSize.PickRingOuter - PocketSize.PickRingBand * 2, 2f)
    }

    @Test
    fun slidersReadNoneMaxOrAPercentage() {
        assertEquals("None", percentText(0f))
        assertEquals("Max", percentText(1f))
        assertEquals("8%", percentText(0.08f))
        assertEquals("60%", percentText(0.6f))
    }

    /** A glyph's ink drawn in a [box]: its paths' points (a stroke's reaching half its width further) over its viewport. */
    private fun ink(v: ImageVector, box: Dp): FloatArray {
        val b = floatArrayOf(Float.MAX_VALUE, -Float.MAX_VALUE, Float.MAX_VALUE, -Float.MAX_VALUE)
        fun walk(g: VectorGroup) {
            for (n in g) {
                if (n is VectorGroup) walk(n)
                if (n !is VectorPath) continue
                val half = if (n.stroke != null) n.strokeLineWidth / 2 else 0f
                var x = 0f
                var y = 0f
                for (p in n.pathData) {
                    when (p) {
                        is PathNode.MoveTo -> { x = p.x; y = p.y }
                        is PathNode.LineTo -> { x = p.x; y = p.y }
                        is PathNode.RelativeMoveTo -> { x += p.dx; y += p.dy }
                        is PathNode.RelativeLineTo -> { x += p.dx; y += p.dy }
                        is PathNode.Close -> {}
                        else -> error("${v.name}: only straight lines are read")
                    }
                    b[0] = minOf(b[0], x - half); b[1] = maxOf(b[1], x + half)
                    b[2] = minOf(b[2], y - half); b[3] = maxOf(b[3], y + half)
                }
            }
        }
        walk(v.root)
        val k = box.value / v.viewportWidth
        // width, height, and the ink's middle from the box's
        return floatArrayOf((b[1] - b[0]) * k, (b[3] - b[2]) * k, ((b[0] + b[1]) / 2 - v.viewportWidth / 2) * k)
    }

    @Test
    fun theClustersGlyphsInkAsMeasured() {
        // the reference's ink (pt), unlit, then a tool's or Layers' in its lit disc; at the old single 26-pt box they were about half
        val want = listOf(
            Triple(ClusterButton.Paint, false, 27.3f to 24f), Triple(ClusterButton.Paint, true, 17.3f to 15.3f),
            Triple(ClusterButton.Smudge, false, 24f to 26f), Triple(ClusterButton.Smudge, true, 15.3f to 16.7f),
            Triple(ClusterButton.Erase, false, 26.7f to 22.7f), Triple(ClusterButton.Erase, true, 17.3f to 14.7f),
            Triple(ClusterButton.Layers, false, 24f to 24f), Triple(ClusterButton.Layers, true, 15.3f to 15.3f),
            Triple(ClusterButton.Gallery, false, 11.3f to 18.7f),
            Triple(ClusterButton.Actions, false, 16f to 16f), Triple(ClusterButton.Actions, true, 16f to 16f),
            Triple(ClusterButton.Adjustments, false, 14.3f to 16.7f), Triple(ClusterButton.Adjustments, true, 14f to 16.3f),
            Triple(ClusterButton.Selection, false, 16f to 15.3f), Triple(ClusterButton.Selection, true, 16f to 14.7f),
            Triple(ClusterButton.Transform, false, 15f to 15.3f), Triple(ClusterButton.Transform, true, 14.7f to 15f),
        )
        for ((b, lit, wh) in want) {
            val (w, h) = ink(glyphOf(b), clusterGlyphBox(b, lit))
            val what = "${b.name}${if (lit) " lit" else ""}"
            // its ink's area as measured
            assertEquals("$what ink", kotlin.math.sqrt(wh.first * wh.second), kotlin.math.sqrt(w * h), 0.45f)
            // and each side, our brush a little squarer than the reference's
            assertEquals("$what wide", wh.first, w, 1f)
            assertEquals("$what tall", wh.second, h, 1f)
        }
        // the eraser is Pocket's own, as wide and tall as measured (the tablet's was 24.6 square)
        assertSame(PocketGlyphs.Erase, glyphOf(ClusterButton.Erase))
        val eraser = ink(glyphOf(ClusterButton.Erase), clusterGlyphBox(ClusterButton.Erase, false))
        assertEquals("eraser wide", 26.7f, eraser[0], 0.1f)
        assertEquals("eraser tall", 22.7f, eraser[1], 0.1f)
        assertEquals("eraser's middle", 0f, eraser[2], 0.1f)
        // the chevron's ink 1.7 left of its button's middle
        val chevron = ink(glyphOf(ClusterButton.Gallery), clusterGlyphBox(ClusterButton.Gallery, false))
        assertEquals("chevron's middle", -1.7f, chevron[2] + PocketSize.ChevronNudge.value, 0.2f)
    }
}
