package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.LayerStats
import java.io.File
import java.util.Calendar
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Actions › Canvas's pages and the interface stepping aside while painting, as measured on a 390 × 844-pt phone. */
class PocketCanvasTabTest {
    private fun near(what: String, want: Float, got: Dp, within: Float = 0.75f) = assertEquals(what, want, got.value, within)

    private val stats = LayerStats(maximum = 246u, used = 1u, assisted = 0u, clipping = 0u, masks = 0u, groups = 0u)
    private val facts = InfoFacts(2048, 2048, 132f, stats, strokes = 4, trackedMs = 4 * 60_000L + 20_000L, fileBytes = 6_510_000L, videoSeconds = 0, video = listOf("Good", "1080p", "H.264"))

    @Test
    fun canvasInformationsRailHoldsSixPagesAsMeasured() {
        assertEquals(listOf("About this artwork", "Dimensions", "Layers", "Color profile", "Video settings", "Statistics"), InfoPage.entries.map { it.label })
        // the cells' tops under a 47-pt safe area: 46, 102, 159, 214, 271, 327
        listOf(46f, 102f, 159f, 214f, 271f, 327f).forEachIndexed { i, y -> near("cell $i", y, infoCellTop(i, 47.dp), 1f) }
        near("rail", 68f, InfoSize.RailWidth)
        near("chosen", 44f, InfoSize.Chosen)
        // Import, Cancel and Done at 216, 268 and 322
        val (importAt, cancel, done) = infoButtonsX(390.dp)
        near("import", 216f, importAt)
        near("cancel", 268f, cancel)
        near("done", 322f, done)
        near("title", 57f, 47.dp + InfoSize.TitleTop)
        near("rows' width", 298f, 390.dp - InfoSize.RowsX - InfoSize.RowsEnd)
    }

    @Test
    fun theRowsStandWhereTheyWereMeasured() {
        // Dimensions: 107, 158 | 229, 280 | 351; Layers: 107 | 178, 229 | 300, 351, 402, 453; Video: 107 to 311 by 51
        val rows = { groups: List<Int> -> infoRowTops(groups, 47.dp + InfoSize.RowsTop).map { it.value } }
        assertEquals(listOf(107f, 158f, 229f, 280f, 351f), rows(listOf(2, 2, 1)))
        assertEquals(listOf(107f, 178f, 229f, 300f, 351f, 402f, 453f), rows(listOf(1, 2, 4)))
        assertEquals(listOf(107f, 158f, 209f, 260f, 311f), rows(listOf(5)))
        // the pages' cards are those groups
        assertEquals(listOf(2, 2, 1), infoGroups(InfoPage.Dimensions, facts).map { it.size })
        assertEquals(listOf(1, 2, 4), infoGroups(InfoPage.Layers, facts).map { it.size })
        assertEquals(listOf(5), infoGroups(InfoPage.Video, facts).map { it.size })
        assertEquals(listOf(3), infoGroups(InfoPage.Statistics, facts).map { it.size })
        // About: the photo at 137, "Made by" at 253, the signature from 298, the dates from 424 (80 each)
        near("photo", 137f, 47.dp + InfoSize.PhotoTop)
        near("made by", 253f, 47.dp + InfoSize.MadeByTop)
        near("signature", 298f, 47.dp + InfoSize.SignatureTop)
        near("signature line", 359f, 47.dp + InfoSize.SignatureTop + InfoSize.SignLineY)
        near("line's left", 115f, InfoSize.RowsX + (298.dp - InfoSize.SignLineWidth) / 2)
        near("dates", 424f, 47.dp + InfoSize.DatesTop)
        // Color profile: the list's header at 183, its rows 49 apart
        near("profiles' header", 183f, 47.dp + InfoSize.ListHeaderTop)
        near("profile row", 49f, InfoSize.ListRow)
    }

    @Test
    fun thePagesReadAsThePhoneShowsThem() {
        assertEquals(
            listOf(listOf("Pixel width" to "2048px", "Pixel height" to "2048px"), listOf("Physical width" to "15.515″", "Physical height" to "15.515″"), listOf("DPI" to "132")),
            infoGroups(InfoPage.Dimensions, facts),
        )
        assertEquals(
            listOf("Maximum layers" to "246", "Layers used" to "1", "Layers available" to "245", "Assisted layers" to "0", "Clipping layers" to "0", "Layer masks" to "0", "Layer groups" to "0"),
            infoGroups(InfoPage.Layers, facts).flatten(),
        )
        assertEquals(
            listOf("Video length" to "00:00:00", "Video quality" to "Good", "Video resolution" to "1080p", "Video file size" to "0.00 MB", "Video codec" to "H.264"),
            infoGroups(InfoPage.Video, facts).flatten(),
        )
        assertEquals(listOf("Total strokes made" to "4", "Tracked time" to "4m", "Total file size" to "6.51 MB"), infoGroups(InfoPage.Statistics, facts).flatten())
        assertTrue(infoGroups(InfoPage.About, facts).isEmpty() && infoGroups(InfoPage.Profile, facts).isEmpty())
        // the readings' own forms
        assertEquals("132.5", dpiText(132.5f))
        assertEquals("2h 5m", trackedText((2 * 60 + 5) * 60_000L))
        assertEquals("0m", trackedText(-5))
        assertEquals("01:02:03", lengthText(3723))
        assertEquals("6.827″", inchesText(2048, 300f))
        val at = Calendar.getInstance().apply { set(2026, Calendar.DECEMBER, 7, 10, 33, 0) }.timeInMillis
        assertEquals("December 7, 2026 at 10:33 AM", dateText(at, Locale.US).replace(Char(0x202F), ' '))
    }

    @Test
    fun thePagesColoursAreTheMeasuredOnesAndTheTabletsDarkOnes() {
        val hex = { c: Color -> "%08X".format(c.toArgb()) }
        assertEquals(
            listOf("FFF2F2F2", "FFEAEAEA", "FFEAEAEA", "FF393939", "FFB1B1B1", "FFDADADA", "FFBCBCBE"),
            listOf(InfoLight.page, InfoLight.rail, InfoLight.card, InfoLight.ink, InfoLight.photo, InfoLight.photoGlyph, InfoLight.placeholder).map(hex),
        )
        val source = File("../../../android/app/src/main/java/io/github/artcraftandroid/procraft/ui/CanvasInfoUi.kt").readText()
        val tablet = { name: String ->
            Regex("""private val $name get\(\) = if \(Pc\.light\) Color\(0x[0-9A-Fa-f]{8}\) else Color\(0x([0-9A-Fa-f]{8})\)""").find(source)?.groupValues?.get(1)?.uppercase()
                ?: error("the tablet's page has no $name")
        }
        val pairs = mapOf(
            "ScreenFill" to InfoDark.page, "RailFill" to InfoDark.rail, "CardFill" to InfoDark.card, "Ink" to InfoDark.ink, "RailIdle" to InfoDark.railIdle,
            "PhotoFill" to InfoDark.photo, "PhotoGlyph" to InfoDark.photoGlyph, "Placeholder" to InfoDark.placeholder, "SignLine" to InfoDark.signLine, "CapsuleFill" to InfoDark.button,
        )
        for ((name, ours) in pairs) assertEquals(name, tablet(name), hex(ours))
    }

    @Test
    fun theBarsThatStepAsideAreTheClusterAndTheSideBar() {
        // upright: the cluster at (24, 47) 96 × 48, the sliders 37 × 112 at (5, 300) and (5, 432)
        val upright = barEdges(clusterOrigin(false, 0.dp, 47.dp), false, sideSliderSpots(390.dp, 844.dp, false, 0.dp, false, true))
        assertEquals(listOf(Edges(24f, 47f, 120f, 95f), Edges(5f, 300f, 42f, 412f), Edges(5f, 432f, 42f, 544f)), upright)
        // expanded, 246 × 96; the right hand's sliders at the right edge; the second slider switched off
        assertEquals(Edges(24f, 47f, 270f, 143f), barEdges(clusterOrigin(false, 0.dp, 47.dp), true, emptyList()).single())
        assertEquals(listOf(348.dp to 300.dp), sideSliderSpots(390.dp, 844.dp, false, 0.dp, true, false))
        // turned: the cluster at (63, 24), the sliders at x 41, y 108 and 240
        assertEquals(63.dp to 24.dp, clusterOrigin(true, 47.dp, 0.dp))
        assertEquals(listOf(41.dp to 108.dp, 41.dp to 240.dp), sideSliderSpots(844.dp, 390.dp, true, 47.dp, false, true))
    }

    @Test
    fun theBarsStepAsideOnlyOverTheCanvas() {
        // a 100 × 200 canvas at half size from (10, 20); turned a quarter
        assertEquals(Edges(10f, 20f, 60f, 120f), canvasEdges(listOf(0.5f, 0f, 0f, 0.5f, 10f, 20f), 100, 200))
        assertEquals(Edges(0f, 0f, 200f, 100f), canvasEdges(listOf(0f, 1f, -1f, 0f, 200f, 0f), 100, 200))
        assertNull(canvasEdges(listOf(1f, 0f), 100, 100))
        val bars = barEdges(clusterOrigin(false, 0.dp, 47.dp), false, sideSliderSpots(390.dp, 844.dp, false, 0.dp, false, true)).map { it.scaled(3f) }
        // the whole screen's canvas (3 px a point) lies under them; one zoomed out in the middle doesn't
        assertTrue(barsCover(Edges(0f, 0f, 1170f, 2532f), bars))
        assertFalse(barsCover(Edges(300f, 600f, 900f, 1800f), bars))
        // one reaching under the side bar only
        assertTrue(barsCover(Edges(100f, 1000f, 900f, 1200f), bars))
        assertFalse(barsCover(null, bars))
    }

    @Test
    fun cropAndResizesCardSitsAsMeasured() {
        // pulled up from 385.4: the size fields 153 wide at 19 and 218, the link 34 wide at 178, from 463
        val card = cardFrame(390.dp, 844.dp, CardSize.CropHeight)
        val field = cropFieldWidth(card.width)
        near("fields", 463f, card.y + CropSize.FieldsTop)
        near("field width", 153f, field)
        near("width field", 19f, card.x + CropSize.FieldInset)
        near("link", 178f, card.x + CropSize.FieldInset + field + CropSize.LinkGap)
        near("height field", 218f, card.x + CropSize.FieldInset + field + CropSize.LinkGap * 2 + CropSize.LinkWidth)
        // DPI, Resample canvas and Snapping in a card 356 wide from 513, 130 tall; the turn from 651
        near("group", 513f, card.y + CropSize.GroupTop)
        near("group width", 356f, card.width - CropSize.GroupInset * 2)
        near("group height", 130f, CropSize.GroupRows.fold(0.dp) { a, b -> a + b })
        near("rotation", 651f, card.y + CropSize.RotationTop)
        near("track", 335.3f, card.width - CropSize.GroupInset * 2 - CropSize.TrackInset * 2, 1f)
        near("thumb", 15f, CropSize.ThumbWidth, 0.5f)
        near("thumb height", 9f, CropSize.ThumbHeight, 0.5f)
        // the turn: none in the middle, a half turn either way at the ends, settling on none near it
        assertEquals(0f, cropTurnAt(0.5f), 0f)
        assertEquals(-180f, cropTurnAt(0f), 0f)
        assertEquals(180f, cropTurnAt(1f), 0f)
        assertEquals(0f, cropTurnAt(0.504f), 0f)
        assertEquals(0.5f, cropTurnPlace(0f), 0f)
        assertEquals("0.0°", cropTurnText(0f))
        // the frame's marks: 36 long, 2.7 thick
        near("mark", 36f, CropSize.MarkLength, 0.5f)
        near("mark width", 2.7f, CropSize.MarkWidth, 0.1f)
    }
}
