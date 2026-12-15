package io.github.artcraftandroid.procraftpocket

import androidx.compose.material3.Typography
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.math.abs
import kotlin.math.roundToInt

/** What the third 12-11 S25 round changed: Back on the gallery, and the words' letter spacing held to the phone's measured widths. */
class PocketMeasured34Test {
    private val dir = "src/main/java/io/github/artcraftandroid/procraftpocket"

    private fun GalleryOpen.without(b: GalleryBack): GalleryOpen = when (b) {
        GalleryBack.Alert -> copy(alert = false)
        GalleryBack.Menu -> copy(menu = false)
        GalleryBack.Preview -> copy(preview = false)
        GalleryBack.CustomCanvas -> copy(customCanvas = false)
        GalleryBack.NewCanvas -> copy(newCanvas = false)
        GalleryBack.Wait -> copy(deleting = false)
        GalleryBack.CellMenu -> copy(cellMenu = false)
        GalleryBack.Select -> copy(selecting = false)
        GalleryBack.Stack -> copy(stack = false)
    }

    @Test
    fun backOnTheGalleryClosesWhatIsOpenBeforeLeaving() {
        // the New canvas sheet open: Back left the app (the gallery took Back only for an open stack)
        assertEquals(GalleryBack.NewCanvas, galleryBack(GalleryOpen(newCanvas = true)))
        assertEquals(GalleryBack.NewCanvas, galleryBack(GalleryOpen(newCanvas = true, stack = true)))
        // each alone
        assertEquals(GalleryBack.Alert, galleryBack(GalleryOpen(alert = true)))
        assertEquals(GalleryBack.Menu, galleryBack(GalleryOpen(menu = true)))
        assertEquals(GalleryBack.Preview, galleryBack(GalleryOpen(preview = true)))
        assertEquals(GalleryBack.CellMenu, galleryBack(GalleryOpen(cellMenu = true)))
        assertEquals(GalleryBack.Select, galleryBack(GalleryOpen(selecting = true)))
        assertEquals(GalleryBack.Stack, galleryBack(GalleryOpen(stack = true)))
        assertEquals(GalleryBack.Wait, galleryBack(GalleryOpen(deleting = true)))
        // all open: one Back each, the innermost first, then the app may go
        var open = GalleryOpen(true, true, true, true, true, true, true, true, true)
        for (b in listOf(GalleryBack.Alert, GalleryBack.Menu, GalleryBack.Preview, GalleryBack.CustomCanvas, GalleryBack.NewCanvas, GalleryBack.Wait, GalleryBack.CellMenu, GalleryBack.Select, GalleryBack.Stack)) {
            assertEquals(b, galleryBack(open))
            open = open.without(b)
        }
        assertNull(galleryBack(open))
        assertNull(galleryBack(GalleryOpen()))
        // the gallery's Back takes it whenever anything is open, and closes the sheet itself
        val gallery = File("$dir/PocketGalleryScreen.kt").readText()
        assertFalse(gallery.contains("BackHandler(enabled = vm.openStack != null)"))
        assertTrue(gallery.contains("androidx.activity.compose.BackHandler(enabled = backCloses != null) {"))
        assertTrue(gallery.contains("newCanvas = vm.newCanvasOpen, deleting = vm.deleting != null, cellMenu = swiped != null, selecting = selecting, stack = vm.openStack != null,"))
        assertTrue(gallery.contains("GalleryBack.NewCanvas -> vm.newCanvasOpen = false"))
        assertTrue(gallery.contains("GalleryBack.Stack -> vm.closeStack()"))
    }

    @Test
    fun pocketsTextHasNoLetterSpacingAndTheTabletKeepsItsOwn() {
        val m = Typography()
        val p = PocketTypography
        val pairs = listOf(
            m.displayLarge to p.displayLarge, m.displayMedium to p.displayMedium, m.displaySmall to p.displaySmall,
            m.headlineLarge to p.headlineLarge, m.headlineMedium to p.headlineMedium, m.headlineSmall to p.headlineSmall,
            m.titleLarge to p.titleLarge, m.titleMedium to p.titleMedium, m.titleSmall to p.titleSmall,
            m.bodyLarge to p.bodyLarge, m.bodyMedium to p.bodyMedium, m.bodySmall to p.bodySmall,
            m.labelLarge to p.labelLarge, m.labelMedium to p.labelMedium, m.labelSmall to p.labelSmall,
        )
        for ((material, pocket) in pairs) {
            assertEquals(0.sp, pocket.letterSpacing)
            // only the spacing goes
            assertEquals(material.copy(letterSpacing = 0.sp), pocket)
        }
        // what Text drew in had 0.5 between letters
        assertEquals(0.5.sp, m.bodyLarge.letterSpacing)
        assertEquals(16.sp, p.bodyLarge.fontSize)
        assertEquals(24.sp, p.bodyLarge.lineHeight)
        assertTrue(File("$dir/PocketTheme.kt").readText().contains("MaterialTheme(colorScheme = scheme, typography = PocketTypography)"))
        // the tablet app's theme is its own: untouched (its tracking kept to the scripts it was
        // measured in)
        val tablet = File("../../../android/app/src/main/java/io/github/artcraftandroid/procraft/ui/Type.kt").readText()
        assertTrue(tablet.contains("TextStyle(fontFamily = family, letterSpacing = if (tracked) TRACKING.em else 0.em, platformStyle = PlatformTextStyle(includeFontPadding = false))"))
        assertFalse(tablet.contains("PocketTypography"))
    }

    /** The S25's pixels a dp. */
    private val s25 = 329f / 160f

    /** The width one gap between letters takes at [spacing] (sp) on the S25: whole pixels, as Android lays letters. */
    private fun gap(spacing: Float): Float = (spacing * s25).roundToInt() / s25

    /** A word as read on the S25 with Material's 0.5 between letters ([read] dp of ink), and as measured on the phone. */
    private class Word(val text: String, val read: Float, val measured: Float) {
        fun at(spacing: Float, gap: (Float) -> Float): Float = read + (text.length - 1) * (gap(spacing) - gap(0.5f))
    }

    @Test
    fun wordsRunAsWideAsTheMeasuredOnes() {
        assertEquals(1f / s25, gap(0.5f), 1e-6f)
        val body = PocketTypography.bodyLarge.letterSpacing.value
        assertEquals(0f, body, 0f)
        // rows and pills (17 and 13): 0.5 between letters ran 2.8 to 7.4 wider than the phone's; without it 0.1 to 2.1
        val words = listOf(
            Word("Screen Size", 88.5f, 84.0f), Word("Square", 53.0f, 49.7f), Word("4 × 6 Photo", 86.1f, 83.3f),
            Word("Paper", 43.3f, 40.7f), Word("Comic", 47.7f, 45.0f), Word("2048 × 2048px", 89.5f, 83.0f),
            Word("Insert a file", 85.1f, 77.7f), Word("Take a photo", 98.2f, 91.3f), Word("Add text", 63.2f, 59.3f),
            Word("Cut", 24.8f, 23.7f), Word("Copy canvas", 96.8f, 91.3f),
            // QuickMenu's capsule words at 15 (the phone's text frame)
            Word("Flip horizontally", 97.8f, 90.0f),
        )
        for (w in words) {
            val before = w.at(0.5f, ::gap) - w.measured
            val after = w.at(body, ::gap) - w.measured
            println("%-18s %.1f wide for %.1f (was %.1f)".format(w.text, w.at(body, ::gap), w.measured, w.read))
            assertTrue(w.text, abs(after) < abs(before))
            assertTrue(w.text, abs(after) <= 2.2f)
        }
        // bold titles (20 and over) are the other way: narrower than the phone's without the spacing, so they keep it
        assertEquals(0.5.sp, PocketSize.TitleTracking)
        val titles = listOf(Word("New canvas", 138.6f, 138.3f), Word("Actions", 79.8f, 80.0f), Word("Gradient Library", 149.8f, 153.7f))
        for (w in titles) {
            val kept = w.at(PocketSize.TitleTracking.value, ::gap) - w.measured
            val none = w.at(0f, ::gap) - w.measured
            println("%-18s %.1f wide for %.1f (%.1f without the spacing)".format(w.text, w.at(PocketSize.TitleTracking.value, ::gap), w.measured, w.at(0f, ::gap)))
            assertTrue(w.text, abs(kept) < abs(none))
            assertTrue(w.text, abs(kept) <= 4f)
        }
        // every bold title takes it: the sheets' header, cards, bars, alerts, the gallery's wordmark and stack name
        val withTracking = File(dir).listFiles()!!.filter { it.name.endsWith(".kt") }.sumOf { f -> f.readText().split("letterSpacing = PocketSize.TitleTracking").size - 1 }
        assertEquals(22, withTracking)
        val sheet = File("$dir/PocketSheet.kt").readText()
        assertTrue(sheet.contains("color = c.title, fontSize = titleSize.value.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1"))
    }

    @Test
    fun quickMenuWordsKeepTheirSizeWithoutTheSpacing() {
        // the capsule's words measured in the style drawn, now with no spacing
        val style = quickLabelStyle(PocketTypography.bodyLarge, 15f)
        assertEquals(0.sp, style.letterSpacing)
        assertEquals(15.sp, style.fontSize)
        // "Flip horizontally": 90.0 of letters at 15, the phone's own 90: kept at 15 (33a set it to 13.7 to fit 97.8)
        val letters = Word("Flip horizontally", 97.8f, 90f).at(0f, ::gap)
        assertEquals(90.0f, letters, 0.05f)
        val size = quickLabelSize { s -> (letters * s / 15f).dp }
        println("Flip horizontally: size %.3f (%.2f wide)".format(size, letters * size / 15f))
        assertTrue(size >= 14.9f)
        assertTrue(letters * size / 15f <= QuickMenuSize.LabelWidth.value)
        // with the old spacing it would still have come down
        assertTrue(quickLabelSize { s -> (letters * s / 15f + 16 * gap(0.5f)).dp } < 14f)
    }
}
