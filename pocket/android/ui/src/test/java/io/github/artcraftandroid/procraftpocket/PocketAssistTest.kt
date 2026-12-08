package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.AnimationPlayback
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Animation Assist's and Page Assist's bar and sheets, as measured on a 390 × 844-pt phone. */
class PocketAssistTest {
    private fun near(what: String, want: Float, got: Dp, within: Float = 0.75f) = assertEquals(what, want, got.value, within)

    @Test
    fun theBarSitsAsMeasured() {
        // the bar: 358 × 130 at (16, 692)
        val f = assistBarFrame(390.dp, 844.dp)
        near("left", 16f, f.x)
        near("top", 692f, f.y)
        near("right", 374f, f.x + f.width)
        near("bottom", 822f, f.y + f.height)
        // Play 44 at (28, 704); Settings and Add 41.6 at 264.7 and 319.3, from 705
        near("play", 28f, f.x + AssistSize.PlayX)
        near("play top", 704f, f.y + AssistSize.PlayTop)
        near("play disc", 44f, AssistSize.Play)
        near("settings", 264.7f, f.x + AssistSize.SettingsX)
        near("add", 319.3f, f.x + AssistSize.AddX)
        near("buttons top", 705f, f.y + AssistSize.ButtonTop, 0.5f)
        near("button", 41.6f, AssistSize.Button, 0.5f)
        near("triangle", 18.6f, AssistSize.PlayGlyph, 0.5f)
        // the strip 28.7-361.3 by 761-811; one frame 44 at 173; its underline 48 wide at 171, 815-817
        val strip = f.width - AssistSize.StripInset * 2
        near("strip left", 28.7f, f.x + AssistSize.StripInset, 0.5f)
        near("strip right", 361.3f, f.x + AssistSize.StripInset + strip, 0.5f)
        near("strip top", 761f, f.y + AssistSize.StripTop)
        near("strip bottom", 811f, f.y + AssistSize.StripTop + AssistSize.StripHeight)
        near("frame", 173f, f.x + AssistSize.StripInset + (strip - AssistSize.Frame) / 2, 0.5f)
        near("frame top", 764f, f.y + AssistSize.StripTop + (AssistSize.StripHeight - AssistSize.Frame) / 2, 0.5f)
        near("underline", 171f, f.x + AssistSize.StripInset + (strip - AssistSize.UnderlineWidth) / 2, 0.5f)
        near("underline top", 815f, f.y + AssistSize.StripTop + AssistSize.StripHeight + AssistSize.UnderlineGap)
        near("underline height", 2f, AssistSize.UnderlineHeight)
        // Page Assist's pages 43, 6 apart
        near("page", 43f, AssistSize.Page)
        near("gap", 6f, AssistSize.FrameGap)
    }

    @Test
    fun theSheetsRowsSitAsMeasured() {
        val f = cardFrame(390.dp, 844.dp, AssistSize.SheetHeight)
        near("sheet top", 393.7f, f.y, 0.5f)
        near("title", 38f, f.x + AssistSize.SheetTitleX)
        // Settings: Loop, Ping-Pong, One Shot at 466.7, 506.7, 546.7 to 586.7
        val play = f.y + AssistSize.GroupTop
        listOf(466.7f, 506f, 547f).forEachIndexed { i, y -> near("playback $i", y, play + AssistSize.PlaybackRow * i, 0.8f) }
        near("playback end", 586f, play + AssistSize.PlaybackRow * 3, 0.8f)
        // the sliders' card from 594, rows 602, 666, 729 (53 tall), ending 782; their track at 638.3, 39.3-350.7
        val sliders = play + AssistSize.PlaybackRow * 3 + AssistSize.SliderGroupGap
        near("sliders card", 594f, sliders, 0.8f)
        listOf(602f, 666f, 729f).forEachIndexed { i, y -> near("slider $i", y, sliders + AssistSize.SliderPad + (AssistSize.SliderRow + AssistSize.SliderGap) * i, 0.8f) }
        val end = sliders + AssistSize.SliderPad + AssistSize.SliderRow * 3 + AssistSize.SliderGap * 2
        near("sliders end", 782f, end, 0.8f)
        near("track", 638.3f, sliders + AssistSize.SliderPad + AssistSize.SliderTrackMid, 0.8f)
        near("track left", 39.3f, f.x + AssistSize.GroupInset + AssistSize.SliderTrackInset, 0.5f)
        near("track right", 350.7f, f.x + f.width - AssistSize.GroupInset - AssistSize.SliderTrackInset, 0.5f)
        near("controls", 791f, end + AssistSize.GroupGap, 0.8f)
        // Frame options: Hold duration at 464; Duplicate and Delete at 526 and 570; the switches' rows from 622
        val options = f.y + AssistSize.OptionsTop
        near("hold", 464f, options, 0.5f)
        val buttons = options + AssistSize.SliderRow + AssistSize.GroupGap
        near("duplicate", 526f, buttons, 0.5f)
        near("delete", 570f, buttons + AssistSize.SwitchRow + GuideSize.Line, 0.8f)
        near("switches", 622f, buttons + AssistSize.SwitchRow * 2 + GuideSize.Line + AssistSize.GroupGap, 1f)
        // the switches end 6 in from the cards' right (361)
        near("switch right", 361f, f.x + f.width - AssistSize.GroupInset - AssistSize.SwitchEnd)
    }

    @Test
    fun theSettingsReadAsThePhoneShowsThem() {
        assertEquals(listOf("Loop", "Ping-Pong", "One Shot"), PLAYBACKS.map { it.second })
        assertEquals(listOf(AnimationPlayback.LOOP, AnimationPlayback.PING_PONG, AnimationPlayback.ONE_SHOT), PLAYBACKS.map { it.first })
        // 15 frames a second sits at 0.23 of the slider (1 to 60); onion skins None to Max; opacity "60 %"
        assertEquals(0.237f, fpsPlace(15), 0.002f)
        assertEquals(15, fpsAt(fpsPlace(15)))
        assertEquals(1, fpsAt(0f))
        assertEquals(60, fpsAt(1f))
        assertEquals("None", onionText(0))
        assertEquals("4", onionText(4))
        assertEquals("Max", onionText(MAX_ONION))
        assertEquals("60 %", onionOpacityText(0.6f))
        assertEquals("None", holdText(0))
        assertEquals("3", holdText(3))
        // the current frame's place: the first place showing it
        assertEquals(1, currentPlace(listOf(0, 1, 1, 2), 1))
        assertNull(currentPlace(listOf(0, 1), 5))
        assertNull(currentPlace(listOf(0, 1), null))
    }

    @Test
    fun theBarsColoursAreTheMeasuredOnesAndTheTabletsDarkOnes() {
        val hex = { c: Color -> "%08X".format(c.toArgb()) }
        assertEquals(
            listOf("FFF2F2F2", "FF393939", "FFFAFAFA", "FF000000", "FFD5D7D8"),
            listOf(CardLight.bar, CardLight.barTitle, CardLight.barButton, CardLight.barGlyph, CardLight.strip).map(hex),
        )
        val source = File("../../../android/app/src/main/java/io/github/artcraftandroid/procraft/ui/AnimationUi.kt").readText()
        val tablet = { name: String ->
            Regex("""private val $name get\(\) = if \(Pc\.light\) Color\(0x[0-9A-Fa-f]{8}\) else Color\(0x([0-9A-Fa-f]{8})\)""").find(source)?.groupValues?.get(1)?.uppercase()
                ?: error("the tablet's timeline has no $name")
        }
        for ((name, ours) in mapOf("BarFill" to CardDark.bar, "TrackFill" to CardDark.strip, "BarInk" to CardDark.barTitle)) assertEquals(name, tablet(name), hex(ours))
    }
}
