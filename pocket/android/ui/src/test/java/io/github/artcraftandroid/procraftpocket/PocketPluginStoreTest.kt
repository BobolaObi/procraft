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
    fun aCardSaysWhoMadeItItsDownloadsAndWhenItWasUpdated() {
        assertEquals(listOf("By Jane", "4,321 downloads", "Updated 3 days ago"), storeCardLines(card("Updated 3 days ago")))
        // never released: no line for it
        assertEquals(listOf("By Jane", "4,321 downloads"), storeCardLines(card(null)))
    }
}
