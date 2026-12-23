package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.luminance
import io.github.artcraftandroid.procraft.ui.flairGround
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Pocket's side of the plugin store: what Prefs › Plugins' Browse row and a plugin's card in Browse say. */
class PocketPluginStoreTest {
    /** "Installed" reads on its tint, on a page and on a card, in both looks. */
    @Test
    fun installedReadsOnItsGroundDarkAndLight() {
        for (colours in listOf(PocketDark, PocketLight)) {
            val look = pocketStoreLook(colours)
            for ((faint, under) in listOf(look.page.faint to look.fill, look.faint to look.group.compositeOver(look.fill))) {
                val ground = flairGround(faint).compositeOver(under)
                val (hi, lo) = listOf(look.page.flair.luminance(), ground.luminance()).sortedDescending()
                assertTrue("light: ${colours.light}, ${(hi + 0.05f) / (lo + 0.05f)}", (hi + 0.05f) / (lo + 0.05f) >= 4.5f)
            }
        }
    }

    @Test
    fun theBrowseRowSaysHowManyUpdatesThereAre() {
        assertNull(browseRowEnd(0))
        assertEquals("1 update", browseRowEnd(1))
        assertEquals("3 updates", browseRowEnd(3))
    }

    @Test
    fun updateAllAndAnUpdateRowShowOnlyWhileAnUpdateIsKnownAndRestrictedModeIsOff() {
        assertEquals(false, updateAllShows(0, false))
        assertEquals(true, updateAllShows(2, false))
        assertEquals(false, updateAllShows(2, true))
        assertEquals(true, updateRowShows(listOf("a.b", "c.d"), "c.d", false))
        assertEquals(false, updateRowShows(listOf("a.b"), "c.d", false))
        assertEquals(false, updateRowShows(listOf("c.d"), "c.d", true))
    }

    @Test
    fun theSearchShowsWithMoreThanOnePluginOrWithWordsInIt() {
        assertEquals(false, pluginSearchShows(1, ""))
        assertEquals(false, pluginSearchShows(1, "  "))
        assertEquals(true, pluginSearchShows(2, ""))
        assertEquals(true, pluginSearchShows(1, "grid"))
    }

    @Test
    fun anInstalledPluginsLinesAreItsWordsItsVersionAndAuthorWhatIsTheMatterAndWhatIsSaidOfItsListing() {
        assertEquals(
            listOf("Grids.", "Version 1.2.0 \u00b7 By Jane", "Does nothing.", "Taken off the plugin list on 2026-12-01: Gone."),
            pluginCardLines("Grids.", "Version 1.2.0 \u00b7 By Jane", null, "Does nothing.", "Taken off the plugin list on 2026-12-01: Gone."),
        )
        assertEquals(listOf("Version 1.0.0"), pluginCardLines(" ", "Version 1.0.0", null, null, null))
    }
}
