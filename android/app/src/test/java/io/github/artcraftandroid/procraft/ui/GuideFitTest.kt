package io.github.artcraftandroid.procraft.ui

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Discord (a phone, the Full interface): the Drawing Guide's toolbar ran off an upright phone's
 * sides, its kinds with it, Symmetry out of reach.
 */
class GuideFitTest {
    private fun source(path: String) = File("src/main/java/io/github/artcraftandroid/procraft/$path").readText()

    @Test
    fun kindsNarrowerThanTheirSwitchShareWhatItGivesUp() {
        // as measured where there is room: each kind its own width
        assertEquals(1f, kindsShare(546.dp, listOf(114.dp, 123.dp, 138.dp, 129.dp)), 0f)
        assertEquals(1f, kindsShare(466.dp, listOf(111.dp, 99.dp, 104.dp, 113.dp)), 0f)
        // on an upright phone (379 for the kinds): each the same share narrower, all of them inside
        val share = kindsShare(379.dp, listOf(114.dp, 123.dp, 138.dp, 129.dp))
        assertEquals(375f / 504f, share, 1e-4f)
        assertTrue((114 + 123 + 138 + 129) * share <= 375f + 1e-3f)
        assertEquals(1f, kindsShare(100.dp, emptyList()), 0f)
        assertEquals(0f, kindsShare(0.dp, listOf(10.dp)), 0f)
    }

    @Test
    fun theUprightGuideToolbarFitsAPhonesWidth() {
        // as measured on a tablet held upright
        val tablet = guideUpright(820.dp)
        assertEquals(652f, tablet.panel.value, 0f)
        assertEquals(546f, tablet.kinds.value, 0f)
        assertEquals(620f, tablet.row.value, 0f)
        assertEquals(300f, tablet.half.value, 0f)
        // a phone 411 across: the window less 8 each side, the kinds and rows 16 in, two halves and their 20 gap filling the row
        val phone = guideUpright(411.dp)
        assertEquals(395f, phone.panel.value, 0.01f)
        assertEquals(363f, phone.kinds.value, 0.01f)
        assertEquals(363f, phone.row.value, 0.01f)
        assertEquals(phone.row.value, phone.half.value * 2 + 20f, 0.01f)
        // the kinds' switch and rows stay inside the panel, Symmetry with them
        for (width in listOf(320, 360, 393, 411, 480, 600, 668, 700)) {
            val fit = guideUpright(width.dp)
            assertTrue("$width", fit.panel.value <= width - 16f + 1e-3f)
            assertTrue("$width", fit.kinds.value + 32f <= fit.panel.value + 1e-3f)
            assertTrue("$width", fit.row.value + 32f <= fit.panel.value + 1e-3f)
            assertTrue("$width", fit.half.value > 0f)
        }
        // the toolbar uses them
        val guide = source("ui/GuideUi.kt")
        assertTrue(guide.contains("val fit = guideUpright(windowWidth())"))
        assertTrue(guide.contains("KindsSwitch(fit.kinds,"))
        assertFalse(guide.substringAfter("val fit = guideUpright(windowWidth())").substringBefore("/** A slider's width").contains("300.dp"))
    }
}
