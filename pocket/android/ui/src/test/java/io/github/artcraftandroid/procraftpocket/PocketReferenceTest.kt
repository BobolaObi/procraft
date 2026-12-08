package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Test

/** The Reference window and Time-lapse Replay, as measured on a 390 × 844-pt phone. */
class PocketReferenceTest {
    private fun near(what: String, want: Float, got: Dp, within: Float = 0.75f) = assertEquals(what, want, got.value, within)
    private fun nearF(what: String, want: Float, got: Float, within: Float = 0.75f) = assertEquals(what, want, got, within)
    private val hex = { c: Color -> "%08X".format(c.toArgb()) }

    /** The tablet's colour [name] in [file] (its light value when [light], else its dark one). */
    private fun tablet(file: String, name: String, light: Boolean = false): String {
        val source = File("../../../android/app/src/main/java/io/github/artcraftandroid/procraft/ui/$file").readText()
        val m = Regex("""private val $name get\(\) = if \(Pc\.light\) Color\(0x([0-9A-Fa-f]{8})\) else Color\(0x([0-9A-Fa-f]{8})\)""").find(source)
            ?: error("$file has no $name")
        return m.groupValues[if (light) 1 else 2].uppercase()
    }

    @Test
    fun theWindowFirstSitsAsMeasured() {
        // a square canvas: the card 18-330 by 514.3-826, its picture 203 tall between its bars
        val first = referenceFirstSize(2048, 2048)
        nearF("width", 312f, first.width)
        nearF("picture", 203f, first.height)
        val tall = first.height + REFERENCE_BARS.value
        val at = referenceFirstPlace(844f, tall)
        nearF("left", 18f, at.x)
        nearF("top", 514.3f, at.y)
        nearF("right", 330f, at.x + first.width)
        nearF("bottom", 826f, at.y + tall)
        // the top bar to 578 (to 588 in Image mode), the bottom one from 781
        val top = at.y.dp
        near("header", 578f, top + referenceTopBar(ReferenceMode.Canvas))
        near("image header", 588f, top + referenceTopBar(ReferenceMode.Image))
        near("bottom bar", 781f, top + tall.dp - ReferenceSize.BottomBar)
        // a canvas of another shape: the window takes its shape (the core then keeps it within its least and most)
        nearF("tall canvas", 515f, referenceFirstSize(1000, 2000).height)
        nearF("wide canvas", 47f, referenceFirstSize(2000, 1000).height)
    }

    @Test
    fun itsBarsHoldWhatWasMeasured() {
        val s = ReferenceSize
        val left = 18.dp
        val top = 514.3.dp
        val width = 312.dp
        // the title's ink from x 39.3, its baseline at 546; Clear at 39.3 and Import at 95.3, their baseline at 575
        near("title", 39.3f, left + s.TitleX, 0.5f)
        near("title baseline", 546f, top + s.TitleBaseline, 0.5f)
        near("import", 95.3f, left + s.ImportX, 0.5f)
        near("buttons baseline", 574.7f, top + s.ButtonsBaseline, 0.5f)
        // close: a 44 disc centred at (298, 546)
        near("close", 44f, s.Close)
        near("close x", 298f, left + width - s.CloseEnd - s.Close / 2, 0.5f)
        near("close y", 546f, top + s.CloseMid, 0.5f)
        // the modes' capsule 58-290 by 786.7-820.7; Canvas 60-128 and Image 140-208, 30 tall from 788.7
        val track = referenceTrackWidth(REFERENCE_MODES.size)
        val trackX = left + (width - track) / 2
        val bar = 781.dp
        near("track", 232f, track)
        near("track left", 58f, trackX, 0.5f)
        near("track right", 290f, trackX + track, 0.5f)
        near("track top", 786.7f, bar + s.TrackTop, 0.5f)
        near("track bottom", 820.7f, bar + s.TrackTop + s.TrackHeight, 0.5f)
        near("canvas", 60f, trackX + referenceSegmentX(0), 0.5f)
        near("image", 140f, trackX + referenceSegmentX(1), 0.5f)
        near("segment", 68f, s.Segment, 0.5f)
        near("segment top", 788.7f, bar + s.TrackTop + s.TrackPad, 0.5f)
        near("segment height", 30f, s.TrackHeight - s.TrackPad * 2, 0.5f)
        assertEquals(listOf("Canvas", "Image", "Face"), REFERENCE_MODES)
        // Import image: 180 × 60 at (84, 640), the middle of the window
        near("import image", 84f, left + (width - s.ImportWidth) / 2, 0.5f)
        near("import image top", 640f, top + (312.dp - s.ImportHeight) / 2, 0.5f)
        // the size handles, 60 square, at (0, 781) and (288, 781)
        val (l, r) = referenceHandles(left, 514.dp, width, 312.dp)
        near("left handle", 0f, l.first)
        near("handles top", 781f, l.second)
        near("right handle", 288f, r.first)
        near("handle", 60f, s.Handle)
    }

    @Test
    fun theWindowsColoursAreTheMeasuredOnesAndTheTabletsDarkOnes() {
        assertEquals(
            listOf("FFECECEC", "FFDFDFDF", "FFFEFEFE", "FF000000", "FF393939", "FFEFEFEF", "FF3D3D3D"),
            listOf(ReferenceLight.bar, ReferenceLight.track, ReferenceLight.close, ReferenceLight.title, ReferenceLight.label, ReferenceLight.importFill, ReferenceLight.importInk).map(hex),
        )
        val dark = mapOf(
            "BarFill" to ReferenceDark.bar, "PictureFill" to ReferenceDark.picture, "TitleInk" to ReferenceDark.title, "CloseFill" to ReferenceDark.close,
            "CloseInk" to ReferenceDark.closeInk, "SegmentTrack" to ReferenceDark.track, "ImportFill" to ReferenceDark.importFill, "Muted" to ReferenceDark.importInk,
        )
        for ((name, ours) in dark) assertEquals(name, tablet("ReferenceUi.kt", name), hex(ours))
    }

    @Test
    fun theReplayBarSitsAsMeasured() {
        // the bar 28-362 by 751-816
        val f = replayBarFrame(390.dp, 844.dp)
        near("left", 28f, f.x)
        near("top", 751f, f.y)
        near("right", 362f, f.x + f.width)
        near("bottom", 816f, f.y + f.height)
        // the title's ink from 52, baseline 786; the time's baseline 804.3
        near("title", 52f, f.x + ReplaySize.TextX, 0.8f)
        near("title baseline", 786f, f.y + ReplaySize.TitleBaseline, 0.8f)
        near("time baseline", 804.3f, f.y + ReplaySize.TimeBaseline, 0.8f)
        // Done: a 37.6 disc centred at (329.3, 783.5)
        val (dx, dy) = replayDoneAt(f)
        near("done", 37.6f, ReplaySize.Done, 0.5f)
        near("done x", 329.3f, dx + ReplaySize.Done / 2, 0.5f)
        near("done y", 783.5f, dy + ReplaySize.Done / 2, 0.5f)
    }

    @Test
    fun theReplaysTimeReadsAsThePhoneShowsIt() {
        assertEquals("00:00:00:05", replayTimeText(5, 30))
        assertEquals("00:00:01:00", replayTimeText(30, 30))
        assertEquals("00:01:01:03", replayTimeText(30 * 61 + 3, 30))
        assertEquals("01:00:00:00", replayTimeText(30 * 3600, 30))
        assertEquals("00:00:00:00", replayTimeText(-4, 30))
    }

    @Test
    fun theReplaysColoursAreTheMeasuredOnesAndTheTabletsSurround() {
        assertEquals(
            listOf("FFECEFF0", "FF4A4C4D", "FF6E6E70", "FFE7E9EA"),
            listOf(ReplayLight.bar, ReplayLight.title, ReplayLight.time, ReplayLight.done).map(hex),
        )
        assertEquals(hex(CardLight.card), hex(ReplayLight.bar))
        assertEquals(tablet("TimeLapseUi.kt", "ReplayFill", light = true), hex(ReplayLight.surround))
        assertEquals(tablet("TimeLapseUi.kt", "ReplayFill"), hex(ReplayDark.surround))
        assertEquals(tablet("TimeLapseUi.kt", "GridLine", light = true), hex(ReplayLight.grid))
        assertEquals(tablet("TimeLapseUi.kt", "GridLine"), hex(ReplayDark.grid))
    }
}
