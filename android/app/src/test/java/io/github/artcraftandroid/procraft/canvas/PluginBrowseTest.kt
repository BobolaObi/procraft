package io.github.artcraftandroid.procraft.canvas

import io.github.artcraftandroid.procraft.core.PluginOffer
import io.github.artcraftandroid.procraft.core.PluginRegistryInterface
import io.github.artcraftandroid.procraft.core.RegistryCard
import io.github.artcraftandroid.procraft.core.PluginTurnedOff
import io.github.artcraftandroid.procraft.core.RegistryList
import io.github.artcraftandroid.procraft.core.RegistryOffer
import io.github.artcraftandroid.procraft.core.RegistryPage
import io.github.artcraftandroid.procraft.core.RegistrySort
import io.github.artcraftandroid.procraft.core.UpdateFailure
import io.github.artcraftandroid.procraft.core.UpdateReport
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.lang.reflect.Proxy

/** The plugin store as both interfaces browse it: the list kept then read again, search, a download offered on the import screen before anything is kept, and what Remove and Check for updates tell the store. */
class PluginBrowseTest {
    private fun card(id: String) = RegistryCard(
        id = id, name = id, author = "Jane", authorLine = "By Jane", description = "Does a thing.", repo = "jane/$id", picture = null,
        downloads = 1234uL, downloadsCount = "1,234", downloadsText = "1,234 downloads", updatedText = "Updated 3 days ago",
        tags = emptyList(), installed = null, update = false, badge = null,
    )

    private fun list(vararg ids: String, query: String = "", updates: UInt = 0u) = RegistryList(
        cards = ids.map(::card), summary = "Showing ${ids.size} plugins", note = null, empty = "No plugins found.",
        updates = updates, query = query, sort = RegistrySort.DOWNLOADS, installedOnly = false,
    )

    private fun page(id: String) = RegistryPage(
        card = card(id), versionLine = "Version 1.0.0", repoLine = "github.com/jane/$id", repoUrl = "https://github.com/jane/$id",
        updatedLine = null, updatedUrl = null, authorUrl = null, fundingUrl = null, on = null, canDo = null, restrictedNote = null, readme = emptyList(), noReadme = null, notes = emptyList(), note = null,
    )

    /** A store answering as [answer] says by method name, noting each call. */
    private class Calls {
        val made = mutableListOf<String>()
    }

    private fun registry(calls: Calls, answer: (String, Array<out Any?>) -> Any?): PluginRegistryInterface =
        Proxy.newProxyInstance(PluginRegistryInterface::class.java.classLoader, arrayOf(PluginRegistryInterface::class.java)) { _, m, args ->
            val given = args ?: emptyArray()
            calls.made += (listOf(m.name) + given.map { it.toString() }).joinToString(" ")
            answer(m.name, given)
        } as PluginRegistryInterface

    private fun browse(r: PluginRegistryInterface, told: MutableList<String> = mutableListOf(), offers: MutableList<PluginOffer> = mutableListOf(), installs: IntArray = IntArray(1), keptOff: MutableList<String> = mutableListOf()) =
        PluginBrowse(r, CoroutineScope(Dispatchers.Unconfined), tell = { told += it }, offered = { offers += it }, installed = { installs[0]++ }, keepOff = { keptOff += it }, io = Dispatchers.Unconfined)

    @Test
    fun browseShowsTheListKeptAtOnceThenTheListReadAgain() {
        val calls = Calls()
        val r = registry(calls) { name, _ ->
            when (name) {
                "list" -> list("kept")
                "refresh" -> list("kept", "fresh", updates = 2u)
                else -> null
            }
        }
        val b = browse(r)
        b.open()
        assertEquals(listOf("kept", "fresh"), b.list?.cards?.map { it.id })
        assertEquals(2, b.updates)
        assertFalse(b.reading)
        // opening reads again only if what is kept is old (the core decides): asked without force
        assertTrue(calls.made.contains("refresh false"))
    }

    @Test
    fun aSearchGoesToTheStoreAndItsListShows() {
        val calls = Calls()
        val r = registry(calls) { name, args -> if (name == "search") list("grid", query = args[0] as String) else null }
        val b = browse(r)
        b.search("grid")
        assertEquals("grid", b.query)
        assertEquals(listOf("grid"), b.list?.cards?.map { it.id })
        assertTrue(calls.made.contains("search grid"))
    }

    @Test
    fun aDownloadIsOfferedFirstAndInstalledOnlyOnceAccepted() {
        val calls = Calls()
        val offer = PluginOffer(name = "Grid", message = "Version 1.0.0\nFrom github.com/jane/grid.", refused = null)
        val r = registry(calls) { name, _ ->
            when (name) {
                "offer" -> RegistryOffer(offer, "jane.grid")
                "install" -> null
                "list" -> list("jane.grid")
                "page" -> page("jane.grid")
                else -> null
            }
        }
        val offers = mutableListOf<PluginOffer>()
        val installs = IntArray(1)
        val b = browse(r, offers = offers, installs = installs)
        b.install("jane.grid")
        assertEquals(listOf(offer), offers)
        assertTrue(b.offering)
        assertFalse("nothing installed before it is accepted", calls.made.any { it.startsWith("install") })
        assertNull(b.accept())
        assertTrue(calls.made.contains("install"))
        assertEquals(1, installs[0])
        assertFalse(b.offering)
    }

    @Test
    fun aDownloadRefusedSaysWhyAndOffersNothing() {
        val told = mutableListOf<String>()
        val offers = mutableListOf<PluginOffer>()
        val r = registry(Calls()) { name, _ ->
            if (name == "offerUrl") RegistryOffer(PluginOffer("", "", "Only https addresses can be used."), "") else null
        }
        val b = browse(r, told = told, offers = offers)
        b.urlText = "http://example.com/x.craft-plugin"
        b.installUrl()
        assertEquals(listOf("Only https addresses can be used."), told)
        assertTrue(offers.isEmpty())
        assertFalse(b.offering)
        assertFalse(b.fetching)
    }

    @Test
    fun declineRemoveAndCheckForUpdatesReachTheStore() {
        val calls = Calls()
        val told = mutableListOf<String>()
        val r = registry(calls) { name, _ ->
            when (name) {
                "checkUpdates" -> "1 plugin has an update."
                "list" -> list("a", updates = 1u)
                else -> null
            }
        }
        val b = browse(r, told = told)
        b.decline()
        assertTrue(calls.made.contains("decline"))
        b.removed("jane.grid")
        assertTrue(calls.made.contains("forget jane.grid"))
        b.checkUpdates()
        assertEquals(listOf("1 plugin has an update."), told)
        assertEquals(1, b.updates)
    }

    @Test
    fun updateAllTellsWhatWasDoneAndWhichFailedAndReadsThePluginsAgain() {
        val said = "1 plugin updated.\nAnother wasn't updated: Too big"
        val told = mutableListOf<String>()
        val installs = IntArray(1)
        val r = registry(Calls()) { name, _ ->
            if (name == "updateAll") UpdateReport(updated = listOf("Hello"), failed = listOf(UpdateFailure("Another", "Too big")), said = said) else null
        }
        val b = browse(r, told, installs = installs)
        b.updateAll()
        assertEquals(listOf(said), told)
        assertEquals(1, installs[0])
        assertFalse(b.updatingAll)
    }

    @Test
    fun aPluginTurnedOffAtStartAsBrokenIsKeptAsOffToldOnceAndThePluginsAreReadAgain() {
        val told = mutableListOf<String>()
        val keptOff = mutableListOf<String>()
        val installs = IntArray(1)
        val r = registry(Calls()) { name, _ -> if (name == "turnOffBroken") listOf(PluginTurnedOff("jane.hello", "jane.hello.on", "Hello 1.0.0 was turned off: Crashes.")) else null }
        browse(r, told, installs = installs, keptOff = keptOff).start()
        assertEquals(listOf("jane.hello.on"), keptOff)
        assertEquals(listOf("Hello 1.0.0 was turned off: Crashes."), told)
        assertEquals(1, installs[0])
    }

    @Test
    fun aPluginTurnedOffByAReadOfTheListIsKeptAsOffAndTold() {
        val told = mutableListOf<String>()
        val keptOff = mutableListOf<String>()
        val r = registry(Calls()) { name, _ ->
            when (name) {
                "refresh" -> list("kept")
                "takeTurnedOff" -> listOf(PluginTurnedOff("jane.hello", "jane.hello.on", "Hello 1.0.0 was turned off: Crashes."))
                else -> null
            }
        }
        browse(r, told, keptOff = keptOff).refresh()
        assertEquals(listOf("jane.hello.on"), keptOff)
        assertEquals(listOf("Hello 1.0.0 was turned off: Crashes."), told)
    }
}
