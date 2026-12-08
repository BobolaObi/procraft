package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.GuideType
import io.github.artcraftandroid.procraft.core.SymmetryType
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Test

/** The tool cards (Crop & Resize, Drawing Guide) and the Drawing Guide editor, as measured on a 390 × 844-pt phone. */
class PocketGuideTest {
    private fun near(what: String, want: Float, got: Dp, within: Float = 0.75f) = assertEquals(what, want, got.value, within)

    @Test
    fun theBarAndTheCardsSitAsMeasured() {
        // the bar: x 36-354, y 751-816; Cancel at 266, Done at 314 (31 each); its grabber 66 wide at (162, 746)
        val bar = cardBarFrame(390.dp, 844.dp)
        near("bar left", 36f, bar.x)
        near("bar right", 354f, bar.x + bar.width)
        near("bar top", 751f, bar.y)
        near("bar bottom", 816f, bar.y + bar.height)
        near("bar done", 314f, bar.x + bar.width - CardSize.BarDoneEnd - CardSize.BarButton)
        near("bar cancel", 266f, bar.x + bar.width - CardSize.BarDoneEnd - CardSize.BarButton * 2 - CardSize.BarButtonGap)
        near("bar grabber", 162f, bar.x + (bar.width - CardSize.BarGrabberWidth) / 2)
        near("bar grabber top", 746f, bar.y - CardSize.BarGrabberAbove)
        // pulled up, each as tall as its page, to 836: Crop & Resize from 385.4, the guide from 352.8, Type of Symmetry from 410.3
        for ((tall, top) in listOf(CardSize.CropHeight to 385.4f, CardSize.GuideHeight to 352.8f, CardSize.SymmetryHeight to 410.3f)) {
            val f = cardFrame(390.dp, 844.dp, tall)
            near("card top", top, f.y, 0.5f)
            near("card left", 8f, f.x)
            near("card right", 382f, f.x + f.width)
            near("card bottom", 836f, f.y + f.height, 0.5f)
            // the header's 42-pt discs 15 under the top: Cancel at 271, Done at 324.3
            val (cancel, done) = cardHeadX(f)
            near("cancel", 271f, cancel)
            near("done", 324.3f, done)
            near("disc top", top + 15f, f.y + CardSize.HeadTop, 0.5f)
            near("disc", 42.4f, CardSize.HeadButton, 0.5f)
        }
        near("crop's disc top", 400.3f, cardFrame(390.dp, 844.dp, CardSize.CropHeight).y + CardSize.HeadTop, 0.5f)
        near("guide's disc top", 368f, cardFrame(390.dp, 844.dp, CardSize.GuideHeight).y + CardSize.HeadTop, 0.5f)
        // on a turned phone the card stops 16 under the top
        near("short", 16f, cardFrame(844.dp, 390.dp, CardSize.GuideHeight).y)
    }

    @Test
    fun theGuidesCardIsLaidOutAsMeasured() {
        val f = cardFrame(390.dp, 844.dp, CardSize.GuideHeight)
        // the kinds: 344 × 38.5 at (23, 438.8)
        near("kinds top", 438.8f, f.y + GuideSize.KindsTop, 0.5f)
        near("kinds left", 23f, f.x + GuideSize.KindsInset, 0.5f)
        near("kinds width", 344f, f.width - GuideSize.KindsInset * 2, 0.5f)
        near("kinds height", 38.3f, GuideSize.KindsHeight, 0.5f)
        near("chosen kind", 81.4f, (f.width - GuideSize.KindsInset * 2) / 4 - GuideSize.KindsPadX * 2, 0.5f)
        // the rows' card from 489 to 805.3, rows at 489, 552, 615, 678, 742
        val top = f.y + GuideSize.RowsTop
        near("rows top", 489f, top, 0.5f)
        near("rows bottom", 805.3f, top + guideRowsHeight(f), 0.5f)
        listOf(489f, 552f, 615f, 678.7f, 742f).forEachIndexed { i, y -> near("row $i", y, top + GuideSize.RowPitch * i, 0.8f) }
        // a slider row (Opacity at 552): the track 38.7-346.5 at 591.5, its thumb 15 × 9.6, the value's right at 341.5
        val row = top + GuideSize.RowPitch
        val left = f.x + GuideSize.RowsInset
        val right = left + f.width - GuideSize.RowsInset * 2
        near("track left", 38.7f, left + GuideSize.TrackStart, 0.5f)
        near("track right", 346.5f, right - GuideSize.TrackEnd, 0.5f)
        near("track middle", 591.5f, row + GuideSize.TrackMid, 0.5f)
        near("thumb", 15f, GuideSize.ThumbWidth, 0.5f)
        near("thumb height", 9.6f, GuideSize.ThumbHeight, 0.5f)
        near("value right", 341.5f, right - GuideSize.ValueEnd, 0.5f)
        near("label", 39.5f, left + GuideSize.LabelX, 1f)
        // the colour bar: 36-341.7 at 520.5, 5.6 thick
        near("hue left", 36f, left + GuideSize.HueStart, 0.5f)
        near("hue right", 341.7f, right - GuideSize.HueEnd, 0.5f)
        near("hue middle", 520.5f, top + GuideSize.HueMid, 0.5f)
        // Grid size's pill: right edge 349, 690 to 713.7
        val grid = top + GuideSize.RowPitch * 3
        near("pill right", 349f, right - GuideSize.PillEnd, 0.5f)
        near("pill top", 690f, grid + GuideSize.PillTop, 0.5f)
        near("pill bottom", 713.7f, grid + GuideSize.PillTop + GuideSize.PillHeight, 0.5f)
        // the switch 61 × 27 ending at 353, its knob 35 × 23
        near("switch right", 353.3f, right - GuideSize.SwitchEnd, 0.75f)
        near("switch", 60.6f, PocketSize.SwitchWidth, 0.5f)
        near("switch height", 26.7f, PocketSize.SwitchHeight, 0.5f)
        near("knob", 35f, PocketSize.SwitchKnobWidth, 0.5f)
        near("knob height", 22.7f, PocketSize.SwitchKnobHeight, 0.5f)
        // the separators 15.7 in from each side
        near("line left", 38.7f, left + GuideSize.LineInset, 0.5f)
        near("line right", 351.3f, right - GuideSize.LineInset, 0.5f)
        // Symmetry's type, a row at 736 when scrolled: its capsule 762-775 from 38.7, the chevron at 310, 775
        near("capsule top", 762f, 736.dp + GuideSize.CapsuleTop, 0.5f)
        near("capsule", 13f, GuideSize.CapsuleHeight, 0.5f)
        near("chevron", 310f, left + GuideSize.ChevronX, 0.5f)
        near("chevron top", 775f, 736.dp + GuideSize.ChevronTop, 0.5f)
    }

    @Test
    fun typeOfSymmetryIsLaidOutAsMeasured() {
        val f = cardFrame(390.dp, 844.dp, CardSize.SymmetryHeight)
        val top = f.y + GuideSize.TypeRowsTop
        // rows from 484, 42.3 apart; Back's disc at 23.3; the tick ending at 347
        listOf(484f, 526.3f, 568.3f, 610.7f).forEachIndexed { i, y -> near("type row $i", y, top + GuideSize.TypeRow * i, 0.75f) }
        near("back", 23.3f, f.x + GuideSize.BackX, 0.5f)
        near("tick", 347f, f.x + f.width - GuideSize.RowsInset - GuideSize.TickEnd, 0.5f)
        assertEquals(listOf("Vertical", "Horizontal", "Quadrant", "Radial"), SYMMETRY_TYPES.map { it.second })
        assertEquals("Symmetry: Vertical", symmetryText(SymmetryType.VERTICAL))
        assertEquals("Symmetry: Radial", symmetryText(SymmetryType.RADIAL))
    }

    @Test
    fun eachKindHasItsRows() {
        assertEquals(listOf("2D", "Iso", "Perspective", "Symmetry"), GUIDE_KINDS.map { kindName(it) })
        val five = listOf(GuideRow.Colour, GuideRow.Opacity, GuideRow.Thickness, GuideRow.GridSize, GuideRow.Assisted)
        assertEquals(five, guideRows(GuideType.GRID))
        assertEquals(five, guideRows(GuideType.ISOMETRIC))
        assertEquals(listOf(GuideRow.Colour, GuideRow.Opacity, GuideRow.Thickness, GuideRow.Assisted), guideRows(GuideType.PERSPECTIVE))
        assertEquals(
            listOf(GuideRow.Colour, GuideRow.Opacity, GuideRow.Thickness, GuideRow.Rotational, GuideRow.Assisted, GuideRow.TypeOfSymmetry),
            guideRows(GuideType.SYMMETRY),
        )
        // the values as found: 36%, 64%, Max
        assertEquals("36%", percentText(0.36f))
        assertEquals("64%", percentText(0.64f))
        assertEquals("Max", percentText(1f))
        assertEquals(0.25f, guideLineWidth(0f), 0f)
        assertEquals(1.75f, guideLineWidth(1f), 0f)
    }

    @Test
    fun theCardsColoursAreTheMeasuredOnesAndTheTabletsDarkOnes() {
        val hex = { c: Color -> "%08X".format(c.toArgb()) }
        val k = CardLight
        assertEquals(
            listOf("FFECEFF0", "FFE0E2E3", "FFDEE0E1", "FFD3D5D6", "FF484B49", "FF565756", "FFB3B4B8", "FF151718", "FF0081F5", "FFC8CACB", "FFF0F0F0", "FFE4E4E4", "FFCCCECF", "FF393939", "FF474747"),
            listOf(k.card, k.group, k.guideGroup, k.field, k.title, k.label, k.grabber, k.cross, k.done, k.line, k.track, k.pill, k.capsule, k.glyph, k.mark).map(hex),
        )
        val source = File("../../../android/app/src/main/java/io/github/artcraftandroid/procraft/ui/CropUi.kt").readText()
        val tablet = { name: String ->
            Regex("""private val $name get\(\) = if \(Pc\.light\) Color\(0x[0-9A-Fa-f]{8}\) else Color\(0x([0-9A-Fa-f]{8})\)""").find(source)?.groupValues?.get(1)?.uppercase()
                ?: error("the tablet's crop has no $name")
        }
        val pairs = mapOf(
            "PopoverFill" to CardDark.card, "GroupFill" to CardDark.group, "FieldFill" to CardDark.field, "SettingsInk" to CardDark.ink,
            "Mark" to CardDark.mark, "GridLine" to CardDark.grid, "RowLine" to CardDark.line,
        )
        for ((name, ours) in pairs) assertEquals(name, tablet(name), hex(ours))
    }
}
