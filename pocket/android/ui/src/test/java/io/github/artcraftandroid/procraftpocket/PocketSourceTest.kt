package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.SourceKind
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** The brush studio's pressure curve and Shape and Grain sources, as measured on a 390 × 844-pt phone. */
class PocketSourceTest {
    private fun near(what: String, want: Float, got: Dp, within: Float = 0.6f) = assertEquals(what, want, got.value, within)
    private val column = PocketSize.StudioPaneX + PocketSize.StudioSectionX

    @Test
    fun theCurveSitsAsMeasured() {
        // its nodes' centres span 96-362 across and 460-726 down (a square), the next row 23 under the last
        near("curve left", 96f, column)
        near("curve right", 362f, column + SourceSize.CurveSquare)
        near("curve height", 266f, SourceSize.CurveSquare)
        near("to the next row", 23f, SourceSize.CurveFoot + StudioPageSize.Spacing)
        // on the Pressure page: its section from 387, the rows from 451, the top nodes' centre at 460
        // and the bottom ones' at 726, Size's row at 749
        val rows = PocketSize.StudioPaneTop + StudioPageSize.Top + StudioPageSize.Head
        near("rows", 451f, rows)
        near("top node", 460f, rows + SourceSize.CurveTop)
        near("bottom node", 726f, rows + SourceSize.CurveTop + SourceSize.CurveSquare)
        near("size row", 749f, rows + SourceSize.CurveTop + SourceSize.CurveSquare + SourceSize.CurveFoot + StudioPageSize.Spacing)
        near("node", 16f, SourceSize.Node, 0.3f)
        val pressure = POCKET_STUDIO.first { it.name == "Pressure" }.sections[0].rows
        assertTrue("the curve comes first", pressure[0] === StudioRow.Curve)
        assertEquals(listOf("Size", "Opacity", "Flow", "Bleed"), pressure.drop(1).map { (it as StudioRow.Slider).label })
    }

    @Test
    fun theSourcesSitAsMeasured() {
        // 80-378 x 387-448; the name 24 in (104); the picture 43 across, its right at 361.3
        val left = column - SourceSize.RowBefore
        near("row left", 80f, left)
        near("row right", 378f, left + SourceSize.RowWidth)
        near("row top", 387f, PocketSize.StudioPaneTop + StudioPageSize.Top)
        // the next section 23 under it (from 476), its title's baseline 513.7, its rows from 540
        val next = PocketSize.StudioPaneTop + StudioPageSize.Top + SourceSize.RowHeight + StudioPageSize.Foot
        near("next section", 476f, next)
        near("its title", 513.7f, next + StudioPageSize.TitleBaseline)
        near("its rows", 540f, next + StudioPageSize.Head)
        near("row height", 61f, SourceSize.RowHeight)
        near("name", 104f, left + SourceSize.NameX)
        near("picture right", 361.3f, left + SourceSize.RowWidth - SourceSize.PictureEnd, 0.4f)
        near("picture", 43f, SourceSize.Picture, 0.4f)
        val shape = POCKET_STUDIO.first { it.name == "Shape" }.sections[0].rows[0] as StudioRow.Source
        val grain = POCKET_STUDIO.first { it.name == "Grain" }.sections[0].rows[0] as StudioRow.Source
        assertEquals("Shape Source" to SourceKind.SHAPE, shape.label to shape.kind)
        assertEquals("Grain Source" to SourceKind.GRAIN, grain.label to grain.kind)
    }

    @Test
    fun theBrushPlacesSitAsMeasured() {
        // under a 47-pt status bar: Primary 44 × 61 at (8, 46), Secondary at (8, 110); the shown part marked by a 5-pt bar
        val status = 47.dp
        near("primary", 46f, status + PocketSize.StudioPrimaryTop)
        near("secondary", 110f, status + PocketSize.StudioSecondaryTop)
        near("x", 8f, PocketSize.StudioRailX)
        near("width", 44f, PocketSize.StudioBrushWidth)
        near("height", 61f, PocketSize.StudioBrushHeight)
        near("mark", 5f, PocketSize.StudioIndicator)
        assertTrue("a plain brush marks its one part", studioPlaceMarked(0, dual = false, second = false))
        assertFalse(studioPlaceMarked(1, dual = false, second = false))
        assertTrue("a dual brush marks the part shown", studioPlaceMarked(1, dual = true, second = true))
        assertFalse(studioPlaceMarked(0, dual = true, second = true))
        assertTrue(studioPlaceMarked(0, dual = true, second = false))
    }

    @Test
    fun invertTurnsPaintAround() {
        assertArrayEquals(byteArrayOf(255.toByte(), 0, 127), invertGrey(byteArrayOf(0, 255.toByte(), 128.toByte())))
        assertEquals("a size the core keeps whole", 0, SOURCE_SIDE and (SOURCE_SIDE - 1))
        assertTrue(SOURCE_SIDE in 256..1024)
    }
}
