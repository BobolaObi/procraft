package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The brush studio's sliders and the Grain page's Moving | Texturized, as measured on a 390 × 844-pt phone. */
class PocketStudioRowsTest {
    private fun near(what: String, want: Float, got: Dp, within: Float = 0.5f) = assertEquals(what, want, got.value, within)
    private val column = PocketSize.StudioPaneX + PocketSize.StudioSectionX
    private val trackLeft = column + StudioSliderSize.TrackX
    private fun thumbCentre(v: Float, both: Boolean) = trackLeft + studioThumbCentre(v, both)
    private fun rows(page: String) = POCKET_STUDIO.first { it.name == page }.sections.flatMap { it.rows }
    private fun shown(page: String) = rows(page).filterIsInstance<StudioRow.Slider>().map { it.label to it.shown }

    @Test
    fun theSliderSitsAsMeasured() {
        // Pressure's Size row from 492: its name's baseline 514.7, its value ending at 354; the track
        // 98-360 x 528.7-531.3, its middle 530; the tick 228-230 x 520-540
        val top = 492.dp
        near("name", 98f, column + StudioSliderSize.LabelX, 1.1f)
        near("baseline", 514.7f, top + StudioSliderSize.Baseline)
        near("value end", 354f, column + StudioSliderSize.ValueEnd)
        near("track left", 98.3f, trackLeft)
        near("track right", 359.8f, trackLeft + StudioSliderSize.TrackWidth)
        near("track middle", 530f, top + StudioSliderSize.TrackMid)
        near("track height", 2.6f, StudioSliderSize.TrackHeight, 0.15f)
        near("tick", 229f, trackLeft + StudioSliderSize.TrackWidth / 2)
        near("tick top", 520f, top + StudioSliderSize.TrackMid - StudioSliderSize.TickHeight / 2)
        near("tick width", 2f, StudioSliderSize.TickWidth, 0.1f)
        near("thumb", 16f, StudioSliderSize.ThumbWidth, 0.4f)
        near("thumb height", 10f, StudioSliderSize.ThumbHeight, 0.1f)
        near("row height", 55.33f, StudioSliderSize.Height, 0.05f)
    }

    @Test
    fun theThumbStandsWhereTheValueSays() {
        // both ways: Size 70% at 309.3-324.7, Flow 44% at 276.7-292.3, Speed's Size 0% at 221-237
        near("size 70%", 317f, thumbCentre(0.70f, true))
        near("flow 44%", 284.5f, thumbCentre(0.44f, true))
        near("0%", 229f, thumbCentre(0f, true))
        // one way: Opacity Max ends at 363 (3 past the track), Spacing None begins at 95
        near("max end", 363f, thumbCentre(1f, false) + StudioSliderSize.ThumbWidth / 2)
        near("none start", 95f, thumbCentre(0f, false) - StudioSliderSize.ThumbWidth / 2)
        // a touch puts the thumb's middle under the finger, both ways or one, kept within the ends
        for (v in listOf(-1f, -0.3f, 0f, 0.44f, 1f)) assertEquals(v, studioValueAt(studioThumbCentre(v, true), true), 1e-4f)
        for (v in listOf(0f, 0.25f, 1f)) assertEquals(v, studioValueAt(studioThumbCentre(v, false), false), 1e-4f)
        assertEquals(-1f, studioValueAt((-20).dp, true), 0f)
        assertEquals(1f, studioValueAt(400.dp, false), 0f)
    }

    @Test
    fun theSlidersThatGoBothWaysAreTheMeasuredOnes() {
        // drawn from the middle tick: Pressure's Size and Flow, Speed's Size and Opacity, both Rotations, Grade
        assertEquals(listOf("Size" to Shown.Both, "Opacity" to Shown.Percent, "Flow" to Shown.Both, "Bleed" to Shown.Percent), shown("Pressure"))
        assertEquals(listOf(Shown.Both, Shown.Both, Shown.Percent), shown("Dynamics").take(3).map { it.second })
        assertEquals(Shown.Follow, shown("Shape").first { it.first == "Rotation" }.second)
        assertEquals(Shown.Follow, shown("Grain").first { it.first == "Rotation" }.second)
        assertEquals(Shown.Grade, shown("Wet Mix").first { it.first == "Grade" }.second)
        assertTrue(listOf(Shown.Both, Shown.Follow, Shown.Grade).all(::studioBothWays))
        assertFalse(listOf(Shown.Percent, Shown.Movement, Shown.Zoom, Shown.Size).any(::studioBothWays))
        // as they read: Size 70%, Flow 44%, Speed's Size 0%, Grain's Rotation 0%, Grade 66%, Rotation Follow stroke
        assertEquals("70%", studioText(0.70f, Shown.Both))
        assertEquals("44%", studioText(0.44f, Shown.Both))
        assertEquals("0%", studioText(0f, Shown.Both))
        assertEquals("0%", studioText(0f, Shown.Follow))
        assertEquals("66%", studioText(0.66f, Shown.Grade))
        assertEquals("-50%", studioText(-0.5f, Shown.Both))
        assertEquals("Max", studioText(1f, Shown.Both))
        assertEquals("Follow stroke", studioText(1f, Shown.Follow))
    }

    @Test
    fun thePagesStandAsMeasured() {
        // Stroke path: its title's baseline 424.7, its rows from 451, their thumbs' middles at 489,
        // 559.33, 629.67, 700 and 770.33
        val first = PocketSize.StudioPaneTop + StudioPageSize.Top
        near("title", 424.7f, first + StudioPageSize.TitleBaseline)
        val rows = first + StudioPageSize.Head
        near("rows", 451f, rows)
        val pitch = StudioSliderSize.Height + StudioPageSize.Spacing
        listOf(489f, 559.33f, 629.67f, 700f, 770.33f).forEachIndexed { i, y -> near("thumb ${i + 1}", y, rows + StudioSliderSize.TrackMid + pitch * i, 0.2f) }
        // Stabilization: StreamLine's two rows from 451, the next section at 605 (title 623 + 1.7), its row 669
        val second = rows + pitch + StudioSliderSize.Height + StudioPageSize.Foot
        near("next section", 605f, second, 1.1f)
        near("its row", 669f, second + StudioPageSize.Head, 1.1f)
        // Properties: Orient to screen's switch centred 459.5 (445-474), Smudge Pull's row at 502
        near("switch", 459.5f, rows + StudioPageSize.ToggleMiddle, 0.6f)
        near("after the switch", 502f, rows + StudioPageSize.ToggleRow + StudioPageSize.Spacing)
        // Rendering: six choices 45 apart (names at 463, 508, ... 688, 21 tall), Blending's section at 749
        near("choice name", 463f, rows + (StudioPageSize.ChoiceRow - 21.dp) / 2)
        near("blending", 749f, rows + StudioPageSize.ChoiceRow * 6 + StudioPageSize.Foot)
        near("choice x", 104f, PocketSize.StudioPaneX + PocketSize.StudioSectionX + StudioPageSize.ChoiceX)
    }

    @Test
    fun theShapePageHasItsTouchSection() {
        // Shape Source, then Touch properties (Rotation), then Shape properties (Scatter, Count, Count jitter)
        val sections = POCKET_STUDIO.first { it.name == "Shape" }.sections
        assertEquals(listOf(null, "Touch properties", "Shape properties"), sections.map { it.title })
        assertEquals(listOf("Scatter", "Count", "Count jitter"), sections[2].rows.map { (it as StudioRow.Slider).label })
    }

    @Test
    fun movingAndTexturizedSitAsMeasured() {
        // under Grain behavior (its title at 494): the track 96-362 x 540.7-574.7, the next row at 590;
        // the parts 125 × 30 at 98 and 235, from 542.7
        val top = 540.dp
        near("track left", 96f, column)
        near("track right", 362f, column + StudioKindsSize.TrackWidth)
        near("track top", 540.7f, top + StudioKindsSize.TrackTop, 0.2f)
        near("track foot", 574.7f, top + StudioKindsSize.TrackTop + StudioKindsSize.TrackHeight, 0.2f)
        near("next row", 590f, top + StudioKindsSize.Height + StudioPageSize.Spacing)
        near("moving", 98f, column + StudioKindsSize.PartPad)
        near("moving right", 223f, column + StudioKindsSize.PartPad + StudioKindsSize.PartWidth)
        near("texturized", 235f, column + StudioKindsSize.PartPad + StudioKindsSize.PartWidth + StudioKindsSize.PartGap)
        near("texturized right", 360f, column + StudioKindsSize.PartPad + StudioKindsSize.PartWidth * 2 + StudioKindsSize.PartGap)
        near("part top", 542.7f, top + StudioKindsSize.TrackTop + StudioKindsSize.PartPad, 0.2f)
        near("part height", 30f, StudioKindsSize.PartHeight, 0.1f)
        // the glyph's ink (28 of its 50 frame) 16.7 across
        near("glyph ink", 16.7f, StudioKindsSize.Glyph * (28f / 50f), 0.3f)
        val grain = rows("Grain")
        val kinds = grain[1] as StudioRow.Kinds
        assertEquals(GRAIN_BEHAVIOR, kinds.key)
        assertEquals(listOf("Moving", "Texturized"), kinds.options.map { it.second })
        assertEquals(listOf("Movement", "Scale", "Zoom", "Rotation"), grain.drop(2).map { (it as StudioRow.Slider).label })
        assertTrue("its value is read with the others", GRAIN_BEHAVIOR in POCKET_STUDIO_KEYS)
    }
}
