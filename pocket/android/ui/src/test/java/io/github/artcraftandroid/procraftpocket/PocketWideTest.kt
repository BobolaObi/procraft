package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * One layout rule for every width: on the measured 390-pt phone everything stands as measured; on
 * a 525-dp phone (a wide Android phone) sheets, cards, bars and rows keep their measured margins and
 * take the extra width, buttons keep their size and spread, and right-anchored things keep their
 * distance from the right edge.
 */
class PocketWideTest {
    private fun near(what: String, want: Float, got: Dp, within: Float = 0.1f) = assertEquals(what, want, got.value, within)

    private val narrow = widthExtra(390.dp, false)
    private val wide = widthExtra(525.dp, false)

    @Test
    fun theExtraWidthIsTheDifferenceUprightAndNoneTurned() {
        near("390", 0f, narrow)
        near("525", 135f, wide)
        near("turned", 0f, widthExtra(1138.dp, true))
        near("narrower", -30f, widthExtra(360.dp, false))
    }

    @Test
    fun atTheMeasuredWidthEverythingStandsAsMeasured() {
        near("small segmented", 308f, stretched(PocketSize.SegmentedSmallWidth, narrow))
        near("tall segmented", 344f, stretched(PocketSize.SegmentedTallWidth, narrow))
        near("tool icons", 59f, spread(PocketSize.ToolIconPitch, 6, narrow))
        near("colour tabs", 67f, spread(PocketSize.ColourTabPitch, 5, narrow))
        near("studio rows", 282f, stretched(PocketSize.StudioRowWidth, narrow))
        near("brush rows", 199f, stretched(PocketSize.BrushRowWidth, narrow))
        near("palette card", 358f, stretched(PaletteSize.CardWidth, narrow))
        near("studio track", 262f, stretched(StudioSliderSize.TrackWidth, narrow))
        near("kinds part", 125f, studioKindsPart(stretched(StudioKindsSize.TrackWidth, narrow), 2))
        near("palette grid", 349.3f, paletteGridSize(narrow).first)
        // the Actions tabs don't fit a half sheet (374 inside) as measured: the seven share the row,
        // narrower, 4 apart as measured, the last ending 16 from the right; their icons keep their size
        val actions = actionsTabs(374.dp)
        near("actions tab", 45.43f, actions.width, 0.01f)
        near("actions pitch", 49.43f, actions.pitch, 0.01f)
        near("actions right margin", 16f, 374.dp - (16.dp + actions.pitch * 6 + actions.width), 0.01f)
    }

    @Test
    fun aWidePhonesSegmentedRowsAndToolIconsKeepTheirMargins() {
        // centred in the sheet: 41 each side small, 23 tall
        near("small margin", 41f, (525.dp - stretched(PocketSize.SegmentedSmallWidth, wide)) / 2)
        near("tall margin", 23f, (525.dp - stretched(PocketSize.SegmentedTallWidth, wide)) / 2)
        val pitch = spread(PocketSize.ToolIconPitch, 6, wide)
        val row = pitch * 5 + PocketSize.ToolIconWidth
        near("icons margin", 23f, (525.dp - row) / 2)
        // the icons keep their size
        near("icon", 49f, PocketSize.ToolIconWidth)
    }

    @Test
    fun aWidePhonesTabsSpreadToTheMeasuredRightMargin() {
        // Colours: from 27 on the screen, the last tab ending 27 from the right, as on 390
        val pitch = spread(PocketSize.ColourTabPitch, 5, wide)
        near("colour tabs' right margin", 27f, 525.dp - (PocketSize.ColourTabsX + pitch * 4 + PocketSize.ColourTab))
        near("colour tabs at 390", 27f, 390.dp - (PocketSize.ColourTabsX + spread(PocketSize.ColourTabPitch, 5, narrow) * 4 + PocketSize.ColourTab))
        // Actions in a half sheet (8 in from each side): the seven tabs fit as measured, 16 from each end
        val room = 525.dp - PocketSize.SheetInset * 2
        val actions = actionsTabs(room)
        near("actions tab", 64f, actions.width)
        assertTrue("never closer than measured", actions.pitch >= PocketSize.ActionsTabPitch)
        near("actions right margin", 16f, room - (16.dp + actions.pitch * 6 + actions.width))
    }

    @Test
    fun aWidePhonesBrushLibraryAndStudioReachAcross() {
        // the library: sets 144 at 12, 23 between, brushes to 12 from the right (a full sheet)
        val right = { extra: Dp -> PocketSize.LibraryInset + PocketSize.SetPillWidth + 23.dp + stretched(PocketSize.BrushRowWidth, extra) }
        near("library margin at 390", 12f, 390.dp - right(narrow), 0.5f)
        near("library margin at 525", 12f, 525.dp - right(wide), 0.5f)
        near("sets keep their width", 144f, PocketSize.SetPillWidth)
        // the studio: rows from 96 on the screen to 12 from the right (pane at 68, section 28 in)
        val studioRight = { extra: Dp -> PocketSize.StudioPaneX + PocketSize.StudioSectionX + stretched(PocketSize.StudioRowWidth, extra) }
        near("studio margin at 525", 390f - 378f, 525.dp - studioRight(wide))
        // its sliders: the thumb at the full end stands 5 in from the wider track's end
        val track = stretched(StudioSliderSize.TrackWidth, wide)
        near("wide track", 397f, track)
        near("thumb at max", 392f, studioThumbCentre(1f, false, track))
        assertEquals("touch at the end sets max", 1f, studioValueAt(track - StudioSliderSize.ThumbInset, false, track), 0.001f)
        assertEquals("measured track unchanged", 1f, studioValueAt(StudioSliderSize.TrackWidth - StudioSliderSize.ThumbInset, false), 0.001f)
        near("kinds parts share the capsule", (401f - 4f - 12f) / 2f, studioKindsPart(stretched(StudioKindsSize.TrackWidth, wide), 2))
    }

    @Test
    fun aWidePhonesPaletteCardsAndGridKeepTheirMargins() {
        val cardRight = { extra: Dp -> PaletteSize.CardWidth + extra - (PaletteSize.GridX + paletteGridSize(extra).first) }
        near("grid's right margin", cardRight(narrow).value, cardRight(wide))
        near("rows keep their height", paletteGridSize(narrow).second.value, paletteGridSize(wide).second)
        // the last column's cell starts where the wider pitch puts it
        near("last column", 4f + 9f * (35f + 13.5f), paletteCell(9, wide).first)
        near("measured last column", 4f + 9f * 35f, paletteCell(9).first)
        // the buttons keep their distance from the right edge
        near("add's right gap", 390f - 324f, 525.dp - stretched(PaletteSize.AddX, wide))
    }

    @Test
    fun aWidePhonesGalleryCellsLookAsMeasuredOnlyLarger() {
        val up = galleryGrid(390.dp, false)
        val wideGrid = galleryGrid(525.dp, false)
        near("measured box", 108f, up.thumbBox)
        near("measured names", PocketSize.GalleryNameTop.value, up.nameTop)
        near("wide cell", 244.5f, wideGrid.cell)
        assertEquals("box to cell", up.thumbBox / up.cell, wideGrid.thumbBox / wideGrid.cell, 0.001f)
        near("names follow the box", PocketSize.GalleryNameTop.value + (wideGrid.thumbBox - 108.dp).value, wideGrid.nameTop)
        // turned: as measured
        near("turned box", 151f, galleryGrid(844.dp, true, 47.dp).thumbBox)
    }

    @Test
    fun theGalleryToolbarStandsOnTheButtonsWithASheetsGap() {
        near("three buttons", 56f, galleryToolbarBottom(48.dp, 48.dp))
        near("gestures", 24f, galleryToolbarBottom(24.dp, 0.dp))
        near("no insets", 16f, galleryToolbarBottom(0.dp, 0.dp))
    }

    @Test
    fun colourPickersWidenUntilTheSheetIsTooShort() {
        near("classic at 390", 340f, pickerSide(stretched(340.dp, narrow), 342.dp, 400.dp))
        near("classic on a wide phone with room", 475f, pickerSide(stretched(340.dp, wide), 477.dp, 600.dp))
        near("classic on a wide phone, short sheet", 380f, pickerSide(stretched(340.dp, wide), 477.dp, 380.dp))
        near("harmony at 390", 260f, pickerSide(stretched(260.dp, narrow), 342.dp, 400.dp))
    }

    @Test
    fun valueLinesStandAsMeasured() {
        // card 16 in; the track from 46 to 314 on a 390 screen, the value ending 13 in from the card
        val card = 390.dp - PocketSize.RowInset * 2
        near("track start", 46.4f, PocketSize.RowInset + ValueSize.TrackX)
        near("track end", 313.6f, PocketSize.RowInset + card - ValueSize.TrackEnd)
        near("line pitch", 48.9f, ValueSize.LinePitch)
        // on a wide phone the track takes the extra width, its ends where they were from each side
        val wideCard = 525.dp - PocketSize.RowInset * 2
        near("wide track end gap", 76.4f, 525.dp - (PocketSize.RowInset + wideCard - ValueSize.TrackEnd))
    }

    @Test
    fun valueTracksRunAsMeasured() {
        // #0077FF: red from none to all, green and blue the same
        val rgb = 0x0077FF
        assertEquals(listOf(0x0077FF, 0xFF77FF), valueTrack(ValueLine.Red, rgb, rgb))
        assertEquals(listOf(0x0000FF, 0x00FFFF), valueTrack(ValueLine.Green, rgb, rgb))
        assertEquals(listOf(0x007700, 0x0077FF), valueTrack(ValueLine.Blue, rgb, rgb))
        assertEquals(listOf(0x808080, rgb), valueTrack(ValueLine.Saturation, rgb, rgb))
        assertEquals(listOf(0x000000, 0xFFFFFF), valueTrack(ValueLine.Brightness, rgb, rgb))
        // a thumb takes the track's colour where it stands: red at none is the colour itself
        assertEquals(rgb, trackColourAt(valueTrack(ValueLine.Red, rgb, rgb), 0f))
        assertEquals(0x808080, trackColourAt(listOf(0x000000, 0xFFFFFF), 0.5f))
        assertEquals(0xFFFFFF, trackColourAt(listOf(0x000000, 0xFFFFFF), 1f))
        assertEquals(0x00FF00, trackColourAt(listOf(0xFF0000, 0x00FF00, 0x0000FF), 0.5f))
    }
}
