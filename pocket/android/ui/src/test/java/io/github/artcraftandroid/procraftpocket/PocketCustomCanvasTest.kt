package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Test

/** The custom canvas editor, as measured on a 390 × 844-pt phone under a 47-pt safe area. */
class PocketCustomCanvasTest {
    private fun near(what: String, want: Float, got: Dp, within: Float = 0.75f) = assertEquals(what, want, got.value, within)

    @Test
    fun onlyAKeptListIsReadAsOnesOwnPresets() {
        // nothing kept yet (a new install): no presets of one's own, so the standard ones show once
        assertEquals(null, keptPresetList(null))
        assertEquals(null, keptPresetList(""))
        assertEquals(null, keptPresetList("{\"name\":\"Square\"}"))
        assertEquals("[]", keptPresetList("[]"))
        assertEquals(" [{\"name\":\"Mine\"}] ", keptPresetList(" [{\"name\":\"Mine\"}] "))
    }
    private val safe = 47.dp

    @Test
    fun theRailAndHeaderSitAsMeasured() {
        // the rail 0-81; tabs 65 × 52 at x 8, from 55, 62 apart
        near("rail", 81f, CustomSize.RailWidth)
        listOf(55f, 117f, 179f, 241f).forEachIndexed { i, y -> near("tab $i", y, customTabTop(i, safe), 0.5f) }
        near("tab x", 8f, CustomSize.TabX)
        near("tab", 65f, CustomSize.TabWidth)
        near("tab height", 52f, CustomSize.TabHeight)
        assertEquals(listOf("Dimensions", "Color profile", "Time-lapse settings", "Canvas properties"), CUSTOM_TABS)
        // Cancel centred at (288, 69), Done at (344, 69), Import at 216
        val (importX, cancelX, doneX) = infoButtonsX(390.dp)
        near("import", 216f, importX)
        near("cancel", 288f, cancelX + InfoSize.CancelWidth / 2, 1f)
        near("cancel y", 69f, safe + InfoSize.CancelTop + InfoSize.CancelHeight / 2)
        near("done", 344f, doneX + InfoSize.DoneSize / 2)
        near("done y", 69f, safe + InfoSize.DoneSize / 2)
        // the name's ink from 111.7, its baseline at 120.7
        near("title", 111.7f, CustomSize.TitleX, 2f)
        near("title baseline", 120.7f, safe + CustomSize.TitleBaseline, 0.5f)
    }

    @Test
    fun theRowsSitAsMeasured() {
        val s = CustomSize
        // rows 99-370, 47 tall; labels from 123, values ending at 345
        near("rows", 99f, s.RowsX)
        near("rows right", 370f, 390.dp - s.RowsEnd)
        near("label", 123.7f, s.RowsX + s.LabelX, 1f)
        near("value end", 345f, 390.dp - s.RowsEnd - s.ValueEnd, 0.5f)
        val top = safe + s.RowsTop
        // Dimensions: 146-241 and 266-361, a line at 193
        val sizes = customCardTops(listOf(2, 2), top, s.SizeGap)
        near("width", 146f, sizes[0])
        near("height", 194f, sizes[0] + s.Row + s.Line)
        near("dpi", 266f, sizes[1])
        near("dimensions end", 361f, sizes[1] + s.Row * 2 + s.Line)
        // Time-lapse settings: 146 (three rows to 289), 316 (four), 534 (HEVC)
        val choices = customCardTops(listOf(3, 4, 1), top, s.ChoiceGap)
        near("resolutions", 146f, choices[0])
        near("qualities", 316f, choices[1])
        near("good quality", 364f, choices[1] + s.Row + s.Line)
        near("hevc", 534f, choices[2], 1f)
        // Canvas properties: 146-193 and 209-256
        val props = customCardTops(listOf(1, 1), top, s.PropsGap)
        near("background", 146f, props[0])
        near("hidden", 209f, props[1])
        // Color profile: RGB | CMYK 146-180, segments 128 × 30 at 101 and 240; the list from 204
        near("kind left", 101f, s.RowsX + s.KindPad)
        near("kind right", 240f, s.RowsX + s.KindPad + s.Kind + s.KindGap)
        near("kind end", 370f, s.RowsX + s.KindPad * 2 + s.Kind * 2 + s.KindGap)
        near("kind height", 30f, s.KindHeight - s.KindPad * 2)
        near("list", 204f, top + s.KindHeight + s.ListGap)
    }

    @Test
    fun theKeypadSitsAsMeasured() {
        // keys 58 × 69 at x 44, 105, 166, 227, 288 and y 517, 589, 661, 733 (the keypad from 510)
        val keypad = 844.dp - CustomSize.KeypadHeight
        near("keypad", 510f, keypad)
        listOf(44f, 105f, 166f, 227f, 288f).forEachIndexed { i, x -> near("column $i", x, customKeyAt(i, 0, 390.dp).first, 0.5f) }
        listOf(517f, 589f, 661f, 733f).forEachIndexed { i, y -> near("row $i", y, keypad + customKeyAt(0, i, 390.dp).second, 0.5f) }
        near("key", 58f, CustomSize.KeyWidth, 0.7f)
        near("key height", 69f, CustomSize.KeyHeight)
        // 0 two keys wide (119); Done two tall (to 802)
        near("zero", 119f, CustomSize.KeyWidth + CustomSize.KeyPitchX)
        near("done bottom", 802f, keypad + customKeyAt(4, 2, 390.dp).second + CustomSize.KeyHeight + CustomSize.KeyPitchY)
        assertEquals(listOf("MM", "CM", "IN", "PX"), CustomUnit.entries.map { it.key })
    }

    @Test
    fun typingFillsAFieldAsTheKeypadDoes() {
        assertEquals("2", customTyped("", "2"))
        assertEquals("20", customTyped("2", "0"))
        assertEquals("7", customTyped("0", "7"))
        assertEquals("0.", customTyped("", "."))
        assertEquals("1.5", customTyped(customTyped("1", "."), "5"))
        assertEquals("1.5", customTyped("1.5", "."))
        assertEquals("204", customTyped("2048", "⌫"))
        assertEquals("", customTyped("", "⌫"))
        assertEquals("1234567", customTyped("1234567", "8"))
        assertEquals(listOf("1080p", "2K", "4K"), CUSTOM_RESOLUTIONS.map { it.first })
        assertEquals(listOf("Low quality", "Good quality", "Studio quality", "Lossless"), CUSTOM_QUALITIES)
    }

    @Test
    fun theColoursAreTheMeasuredOnesAndTheTabletsDarkOnes() {
        val hex = { c: Color -> "%08X".format(c.toArgb()) }
        assertEquals(
            listOf("FFF1F1F1", "FFDEDEDE", "FFDEDEDE", "FFD7D7D7", "FFEAEAEA", "FFD4D5DA", "FFFEFEFE", "FFABB1BB", "FF818B96"),
            listOf(CustomLight.page, CustomLight.rail, CustomLight.card, CustomLight.choice, CustomLight.profileRow, CustomLight.keypad, CustomLight.digit, CustomLight.key, CustomLight.unitChosen).map(hex),
        )
        val source = File("../../../android/app/src/main/java/io/github/artcraftandroid/procraft/ui/CustomCanvasUi.kt").readText()
        val tablet = { name: String ->
            Regex("""private val $name get\(\) = if \(Pc\.light\) Color\(0x[0-9A-Fa-f]{8}\) else Color\(0x([0-9A-Fa-f]{8})\)""").find(source)?.groupValues?.get(1)?.uppercase()
                ?: error("the tablet's custom canvas has no $name")
        }
        val dark = mapOf(
            "ScreenFill" to CustomDark.page, "PanelFill" to CustomDark.rail, "Ink" to CustomDark.ink, "IdleInk" to CustomDark.idle, "KeypadFill" to CustomDark.keypad,
            "DigitFill" to CustomDark.digit, "KeyFill" to CustomDark.key, "UnitChosen" to CustomDark.unitChosen, "CapsuleFill" to CustomDark.button,
        )
        for ((name, ours) in dark) assertEquals(name, tablet(name), hex(ours))
    }
}
