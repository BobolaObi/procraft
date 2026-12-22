package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.core.RegistryCard
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Pocket's side of the plugin store: what Prefs › Plugins' Browse row and a plugin's card in Browse say. */
class PocketPluginStoreTest {
    private fun card(updated: String?) = RegistryCard(
        id = "jane.grid", name = "Grid", author = "Jane", authorLine = "By Jane", description = "Grids.", repo = "jane/grid", picture = null,
        downloads = 4321uL, downloadsCount = "4,321", downloadsText = "4,321 downloads", updatedText = updated,
        tags = emptyList(), installed = null, update = false, badge = null,
    )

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

    @Test
    fun aCardSaysWhoMadeItItsDownloadsAndWhenItWasUpdated() {
        assertEquals(listOf("By Jane", "4,321 downloads", "Updated 3 days ago"), storeCardLines(card("Updated 3 days ago")))
        // never released: no line for it
        assertEquals(listOf("By Jane", "4,321 downloads"), storeCardLines(card(null)))
        // one the app comes with that the list doesn't have: nobody counted, so no 0 either
        assertEquals(listOf("By Jane"), storeCardLines(card(null).copy(downloads = null, downloadsCount = null, downloadsText = null)))
    }
}
