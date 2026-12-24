package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.gallery.PALETTE_SLOTS
import io.github.artcraftandroid.procraft.gallery.Palette
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** The Palettes page, its menus and the Delete alert, as measured on a 390 × 844-pt phone. */
class PocketPalettesTest {
    private fun near(what: String, want: Float, got: Dp, within: Float = 0.75f) = assertEquals(what, want, got.value, within)
    private val sheetX = PocketSize.SheetInset
    private val s = PaletteSize

    @Test
    fun theHeaderAndModesSitAsMeasured() {
        // title and the 39-pt camera and Add at 282 and 332, y 411
        near("buttons y", 411f, s.SheetTop + s.ButtonsTop)
        near("camera", 282f, sheetX + s.CameraX)
        near("add", 332f, sheetX + s.AddX)
        near("button", 39f, s.Button)
        // Compact | Cards: track 16-374 × 459.3-493.7, the chosen capsule 177 × 30.4 from 461.3
        near("modes x", 16f, sheetX + s.ModesX)
        near("modes right", 374f, sheetX + s.ModesX + s.ModesWidth)
        near("modes top", 459.3f, s.SheetTop + s.ModesTop)
        near("modes bottom", 493.7f, s.SheetTop + s.ModesTop + s.ModesHeight)
        near("capsule top", 461.3f, s.SheetTop + s.ModesTop + s.ModesInset)
        near("capsule", 30.4f, s.ModesHeight - s.ModesInset * 2)
        near("capsule width", 177f, (s.ModesWidth - s.ModesInset * 2) / 2)
    }

    @Test
    fun theCardsSitAsMeasured() {
        // cards 16-374 from 501.5, 151 tall, the next from 661; corners 16
        near("card x", 16f, sheetX + s.CardX)
        near("card right", 374f, sheetX + s.CardX + s.CardWidth)
        near("card top", 501.5f, s.SheetTop + s.ListTop)
        near("card bottom", 652.5f, s.SheetTop + s.ListTop + s.CardHeight)
        near("next card", 661f, s.SheetTop + s.ListTop + s.CardPitch)
        near("corner", 16f, s.CardCorner, 0.5f)
        // the check 14.4 across centred (34.5, 522.5); names from 50.3 (28.3 unchecked); dots centred at 351.3
        val card = sheetX + s.CardX
        val top = s.SheetTop + s.ListTop
        near("check x", 34.5f, card + s.CheckCentreX, 0.5f)
        near("check y", 522.5f, top + s.HeaderCentreY, 0.5f)
        near("check", 14.4f, s.Check, 0.5f)
        near("name", 50.3f, card + s.NameX, 0.5f)
        near("name unchecked", 28.3f, card + s.NameXUnchecked, 0.5f)
        near("name baseline", 527f, top + s.NameBaseline, 0.5f)
        near("dots", 351.3f, card + s.DotsCentreX, 0.5f)
        near("dot", 3.3f, s.Dot, 0.3f)
    }

    @Test
    fun theCompactGridIsTenByThreeAsMeasured() {
        val card = sheetX + s.CardX
        val top = s.SheetTop + s.ListTop
        // cells 34.3 across, 35 apart: the first at (20, 544), the tenth from 335.7, the last row from 614.3
        val (x0, y0) = paletteCell(0)
        near("first x", 20f, card + x0)
        near("first y", 544f, top + y0)
        near("tenth x", 335.7f, card + paletteCell(9).first)
        near("last row", 614.3f, top + paletteCell(29).second)
        near("eleventh", 544f + 35f, top + paletteCell(10).second)
        near("cell", 34.3f, s.Cell, 0.2f)
        val (w, h) = paletteGridSize()
        near("grid right", 370f, card + s.GridX + w)
        near("grid bottom", 648.3f, top + s.GridTop + h)
        near("grid corner", 12f, s.GridCorner, 1f)
        assertEquals(30, s.COLUMNS * s.ROWS)
    }

    @Test
    fun theMenusOpenWhereMeasured() {
        // Add: Create new, New from file, New from photos | Restore example palettes: 254 × 199 at (78, 449)
        val add = Anchor(332.dp, 411.dp, 371.dp, 450.dp)
        val addHeight = glassMenuHeight(listOf(3, 1))
        near("add height", 199f, addHeight)
        val (ax, ay) = glassMenuOrigin(add, addHeight, 844.dp)
        near("add x", 78f, ax)
        near("add y", 449f, ay)
        near("rows", 40f, MenuSize.GlassRow)
        near("row width", 238f, MenuSize.GlassRowWidth)
        // the active palette's "…": Duplicate, Share | Delete, 254 × 159 at (79, 526)
        val card = sheetX + s.CardX
        val centre = s.SheetTop + s.ListTop + s.HeaderCentreY + 0.2.dp
        val dots = dotsAnchor(Anchor(card + s.DotsCentreX - s.DotsTouch / 2, centre - 20.dp, card + s.DotsCentreX + s.DotsTouch / 2, centre + 20.dp))
        val moreHeight = glassMenuHeight(listOf(2, 1))
        near("more height", 159f, moreHeight)
        val (mx, my) = glassMenuOrigin(dots, moreHeight, 844.dp)
        near("more x", 79f, mx)
        near("more y", 526f, my)
        // the second palette's (Set as active first): 254 × 199, over its dots from 478
        val second = dotsAnchor(Anchor(dots.left, centre + s.CardPitch - 20.dp, dots.right, centre + s.CardPitch + 20.dp))
        val (_, sy) = glassMenuOrigin(second, glassMenuHeight(listOf(3, 1)), 844.dp)
        near("second y", 478f, sy, 1f)
        // a held swatch: Clear swatch alone, 254 × 66 at (60, 578) under the first cell
        near("lone height", 66f, glassMenuHeight(listOf(1)))
        val (cx, cy) = swatchMenuOrigin(Anchor(20.dp, 544.dp, 54.3.dp, 578.3.dp), 390.dp)
        near("clear x", 60f, cx)
        near("clear y", 578f, cy)
    }

    @Test
    fun theDeleteAlertSitsAsMeasured() {
        val m = MenuSize
        val left = (390.dp - m.AlertWidth) / 2
        val top = (844.dp - m.AlertHeight) / 2
        near("card x", 35f, left)
        near("card y", 285f, top)
        near("card bottom", 558f, top + m.AlertHeight)
        near("buttons x", 51f, left + (m.AlertWidth - m.AlertButtonWidth) / 2)
        near("cancel y", 434f, top + m.AlertButtonsTop)
        near("delete y", 494f, top + m.AlertButtonsTop + m.AlertButtonPitch)
        near("capsule", 49f, m.AlertButtonHeight)
        near("capsule width", 288f, m.AlertButtonWidth)
        near("title baseline", 330f, top + m.AlertTitleBaseline)
        near("message", 348f, top + m.AlertMessageTop, 1f)
    }

    @Test
    fun sharedNamesKeepToPlainLetters() {
        assertEquals("My Palette.swatches", shareFileName("My Palette?", "swatches"))
        assertEquals("ab.swatches", shareFileName("a/b", "swatches"))
        assertEquals("Untitled.swatches", shareFileName("  ", "swatches"))
        assertEquals("Untitled", NEW_PALETTE_NAME)
    }

    @Test
    fun aNewPaletteGoesFirst() {
        // Create new palette: "Untitled" at the top of the list, the card from 501.5, checked
        assertEquals(0, NEW_PALETTE_PLACE)
        near("new card top", 501.5f, s.SheetTop + s.ListTop + s.CardPitch * NEW_PALETTE_PLACE)
    }

    private fun palette(name: String, rgb: Int) = Palette(name, List(PALETTE_SLOTS) { if (it == 0) rgb else null })

    @Test
    fun aPaletteReadWhileAQuestionIsOpenLeavesTheOneAskedAbout() {
        // "Delete Palette" asked about Sea, the second; a photo's palette is read meanwhile and joins at the top
        val (sky, sea, sand) = Triple(palette("Sky", 0x2288FF), palette("Sea", 0x004466), palette("Sand", 0xEECC88))
        val now = listOf(palette("Photo", 0x123456), sky, sea, sand)
        assertEquals("Sea goes, not Sky", 2, paletteNow(now, 1, sea))
        // nothing came in: where it was, also with another just like it above
        assertEquals(1, paletteNow(listOf(sky, sea, sand), 1, sea))
        assertEquals(2, paletteNow(listOf(sea, sky, sea), 2, sea))
        // gone meanwhile, or none there as it was asked: nothing is done
        assertNull(paletteNow(listOf(sky, sand), 1, sea))
        assertNull(paletteNow(now, 9, null))
    }
}
