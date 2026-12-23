package io.github.artcraftandroid.procraft.canvas

import io.github.artcraftandroid.procraft.core.PluginInfo
import io.github.artcraftandroid.procraft.core.PluginOffer
import io.github.artcraftandroid.procraft.core.PluginRegistryInterface
import io.github.artcraftandroid.procraft.core.RegistryCard
import io.github.artcraftandroid.procraft.core.PluginSource
import io.github.artcraftandroid.procraft.core.PluginTurnedOff
import io.github.artcraftandroid.procraft.core.RegistryLine
import io.github.artcraftandroid.procraft.core.RegistryList
import io.github.artcraftandroid.procraft.core.RegistryOffer
import io.github.artcraftandroid.procraft.core.RegistryPage
import io.github.artcraftandroid.procraft.core.RegistryShow
import io.github.artcraftandroid.procraft.core.RegistrySort
import io.github.artcraftandroid.procraft.core.UpdateFailure
import io.github.artcraftandroid.procraft.core.UpdateReport
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.lang.reflect.Proxy
import kotlin.coroutines.CoroutineContext

/** The plugin store as both interfaces browse it: the list kept then read again, search, a download offered on the import screen before anything is kept, and what Remove and Check for updates tell the store. */
class PluginBrowseTest {
    private fun card(id: String) = RegistryCard(
        id = id, name = id, author = "Jane", authorLine = "By Jane", description = "Does a thing.", repo = "jane/$id",
        downloads = 1234uL, downloadsCount = "1,234", downloadsText = "1,234 downloads", updatedText = "Updated 3 days ago",
        tags = emptyList(), installed = null, update = false, badge = null,
    )

    private fun list(vararg ids: String, query: String = "", updates: UInt = 0u) = RegistryList(
        cards = ids.map(::card), summary = "Showing ${ids.size} plugins", note = null, empty = "No plugins found.",
        updates = updates, query = query, sort = RegistrySort.DOWNLOADS, show = RegistryShow.ALL,
    )

    private fun page(id: String) = RegistryPage(
        card = card(id), versionLine = RegistryLine("Version: ", "1.0.0"), authorLine = RegistryLine("By ", "Jane"), authorUrl = null,
        repoLine = RegistryLine("Repository: ", "https://github.com/jane/$id"), repoUrl = "https://github.com/jane/$id",
        updatedLine = null, restrictedNote = null, readme = emptyList(), notes = emptyList(), note = null,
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

    private fun browse(r: PluginRegistryInterface, told: MutableList<String> = mutableListOf(), offers: MutableList<PluginOffer> = mutableListOf(), installs: IntArray = IntArray(1), keptOff: MutableList<String> = mutableListOf(), keeps: Boolean = true, io: CoroutineDispatcher = Dispatchers.Unconfined) =
        PluginBrowse(r, CoroutineScope(Dispatchers.Unconfined), tell = { told += it }, offered = { offers += it }, installed = { installs[0]++ }, keepOff = { key -> keptOff += key; keeps }, io = io)

    /** The Plugins page's list: one heading, over every plugin in the order they are kept in; none set apart, none to restore. */
    @Test
    fun thePluginsPageHasOneListUnderOneHeading() {
        val source = java.io.File("src/main/java/io/github/artcraftandroid/procraft/ui/ActionsPanel.kt").readText()
        assertEquals(listOf("Installed plugins"), Regex("""PluginsSection\(tr\("([^"]*)"\)\)""").findAll(source).map { it.groupValues[1] }.toList())
        assertTrue(source.indexOf("BrowsePluginsRow(vm") < source.indexOf("PluginsSection(tr("))
        assertTrue(source.contains("shown.forEach { cardFor(it) }"))
    }

    /** Show is kept while Browse is visited, its page and back too, and is All again as it is opened from the Plugins page; what was installed on a page is read as the person comes back. */
    @Test
    fun whichPluginsShowIsKeptForTheVisitAndFollowsAChangeOnceBack() {
        val calls = Calls()
        var which = RegistryShow.ALL
        val r = registry(calls) { name, given ->
            when (name) {
                "show" -> list("a").copy(show = (given[0] as RegistryShow).also { which = it })
                "list", "comeBack", "refresh" -> list("a").copy(show = which)
                "page", "loadPage" -> page("a")
                else -> null
            }
        }
        val b = browse(r)
        b.openWindow()
        b.open()
        b.show(RegistryShow.NOT_INSTALLED)
        assertEquals(RegistryShow.NOT_INSTALLED, b.show)
        b.openPage("a")
        calls.made.clear()
        // installed or removed on its page: the list under it keeps its places
        b.changed()
        assertTrue(calls.made.contains("list") && !calls.made.contains("comeBack"))
        b.closePage()
        assertTrue(calls.made.contains("comeBack"))
        b.open()
        assertEquals(RegistryShow.NOT_INSTALLED, b.show)
        b.openWindow()
        assertEquals(RegistryShow.ALL, b.show)
    }

    /** Browse's window: Back goes from a page to the list, then out; the import screen comes up over it, and it is there after, on the plugin's page. */
    @Test
    fun theWindowGoesBackAStepAtATimeAndStaysThroughAnInstall() {
        val calls = Calls()
        val offers = mutableListOf<PluginOffer>()
        val b = browse(
            registry(calls) { name, _ ->
                when (name) {
                    "list", "comeBack", "refresh", "show" -> list("a")
                    "page", "loadPage" -> page("a")
                    "offer" -> RegistryOffer(PluginOffer(name = "a", message = "Version 1.0.0", refused = null), "a")
                    else -> null
                }
            },
            offers = offers,
        )
        assertFalse(b.back())
        b.openWindow()
        b.open()
        b.openPage("a")
        b.install("a")
        assertEquals(1, offers.size)
        assertTrue(b.windowOpen && b.offering)
        b.accept()
        assertTrue(b.windowOpen && b.page?.card?.id == "a" && !b.offering)
        assertTrue(b.back() && b.windowOpen && b.page == null)
        assertTrue(b.back() && !b.windowOpen)
        // drawn anew (the screen turned) it keeps its page; closed, its page goes with it
        b.openWindow()
        b.openPage("a")
        b.windowGone()
        assertEquals("a", b.page?.card?.id)
        b.closeWindow()
        b.windowGone()
        assertNull(b.page)
    }

    /** A line of a page: its label in the ink of the other lines, only the link after it in the link's; one that opens nothing all in one. */
    @Test
    fun aLinesLabelAndItsLinkAreInDifferentColours() {
        val (ink, link) = androidx.compose.ui.graphics.Color.Gray to androidx.compose.ui.graphics.Color.Blue
        val line = RegistryLine("Repository: ", "a/b")
        fun colours(of: androidx.compose.ui.text.AnnotatedString) = of.spanStyles.map { of.text.substring(it.start, it.end) to it.item.color }
        val said = io.github.artcraftandroid.procraft.ui.pageLine(line, ink, link)
        assertEquals("Repository: a/b", said.text)
        assertEquals(listOf("Repository: " to ink, "a/b" to link), colours(said).filter { it.first.isNotEmpty() })
        val version = RegistryLine("Version: ", "1.0.1", " (currently installed: 1.0.0)")
        assertEquals("Version: 1.0.1 (currently installed: 1.0.0)", io.github.artcraftandroid.procraft.ui.pageLine(version, ink, null).text)
        assertEquals(setOf(ink), colours(io.github.artcraftandroid.procraft.ui.pageLine(line, ink, null)).map { it.second }.toSet())
    }

    /** A plugin the app comes with that the list doesn't have: its page has no repository, and Install offers it like any other. */
    @Test
    fun aPluginWithoutARepositoryInstallsFromItsPage() {
        val calls = Calls()
        val own = page("own").copy(repoLine = null, repoUrl = null)
        val r = registry(calls) { name, _ ->
            when (name) {
                "page", "loadPage" -> own
                "offer" -> RegistryOffer(PluginOffer(name = "own", message = "Version 1.0.0", refused = null), id = "own")
                else -> null
            }
        }
        val offers = mutableListOf<PluginOffer>()
        val b = browse(r, offers = offers)
        b.openPage("own")
        assertNull(b.page?.repoUrl)
        b.install("own")
        assertEquals(listOf("own"), offers.map { it.name })
        assertTrue(calls.made.contains("offer own"))
    }

    @Test
    fun browseShowsTheListKeptAtOnceThenTheListReadAgain() {
        val calls = Calls()
        val r = registry(calls) { name, _ ->
            when (name) {
                "list", "comeBack" -> list("kept")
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
                "list", "comeBack" -> list("jane.grid")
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
                "list", "comeBack" -> list("a", updates = 1u)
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

    /** A dispatcher that runs what it is given only when told to: the disk's work, still waiting. */
    private class Held : CoroutineDispatcher() {
        val waiting = ArrayDeque<Runnable>()
        override fun dispatch(context: CoroutineContext, block: Runnable) {
            waiting += block
        }
        fun run() {
            while (true) (waiting.removeFirstOrNull() ?: return).run()
        }
    }

    private val brokenHello = PluginTurnedOff("jane.hello", "jane.hello.on", "Hello 1.0.0 was turned off: Crashes.")

    @Test
    fun aBrokenPluginIsOffByTheTimeTheStartGoesOnWithWhatIsSlowLeftForAfter() {
        val calls = Calls()
        val told = mutableListOf<String>()
        val keptOff = mutableListOf<String>()
        val held = Held()
        val r = registry(calls) { name, _ -> if (name == "turnOffBroken") listOf(brokenHello) else null }
        browse(r, told, keptOff = keptOff, io = held).start()
        // off before anything else runs: no artwork has opened, so no plugin has started
        assertEquals(listOf("turnOffBroken"), calls.made)
        assertTrue("the settings are written off the main thread", keptOff.isEmpty() && told.isEmpty())
        held.run()
        assertEquals(listOf("jane.hello.on"), keptOff)
        assertEquals(listOf("Hello 1.0.0 was turned off: Crashes."), told)
    }

    @Test
    fun aBrokenPluginIsDoneOnlyOnceItsBeingOffIsKept() {
        val order = mutableListOf<String>()
        val r = registry(Calls()) { name, args ->
            when (name) {
                "turnOffBroken", "takeTurnedOff" -> listOf(brokenHello)
                "refresh" -> list("kept")
                "offKept" -> null.also { order += "done ${args[0]}" }
                else -> null
            }
        }
        fun kept(keeps: Boolean) = PluginBrowse(r, CoroutineScope(Dispatchers.Unconfined), tell = {}, offered = {}, installed = {}, keepOff = { order += "kept $it"; keeps }, io = Dispatchers.Unconfined)
        kept(true).start()
        assertEquals(listOf("kept jane.hello.on", "done [jane.hello]"), order)
        order.clear()
        kept(true).refresh()
        assertEquals(listOf("kept jane.hello.on", "done [jane.hello]"), order)
        // the settings couldn't be written: not done, so the next start turns it off and tells it again
        order.clear()
        kept(false).start()
        assertEquals(listOf("kept jane.hello.on"), order)
    }

    @Test
    fun theStoreIsReadAgainOnlyWhenAPluginGoesOnOrOffComesOrGoes() {
        fun info(id: String, on: Boolean = false, version: String = "1.0.0", problem: String? = null) = PluginInfo(
            id = id, name = id, description = "", source = PluginSource.FILE, holds = emptyList(), version = version,
            publisher = "", experimental = false, on = on, onKey = "$id.on", problem = problem, controls = emptyList(),
            brushControls = emptyList(), actions = emptyList(), kinds = emptyList(), layerKinds = emptyList(),
            permissions = emptyList(), features = emptyList(), top = emptyList(), api = 0u,
        )
        val calls = Calls()
        val b = browse(registry(calls) { _, _ -> null })
        fun reads(vararg plugins: PluginInfo, restricted: Boolean = false): Int {
            calls.made.clear()
            b.follow(plugins.toList(), restricted)
            return calls.made.count { it == "updates" }
        }
        assertEquals(1, reads(info("a")))
        // a value set: the same plugins
        assertEquals(0, reads(info("a")))
        assertTrue(calls.made.isEmpty())
        assertEquals("turned on", 1, reads(info("a", on = true)))
        assertEquals("installed", 1, reads(info("a", on = true), info("b")))
        assertEquals("updated", 1, reads(info("a", on = true), info("b", version = "1.1.0")))
        assertEquals("removed", 1, reads(info("a", on = true)))
        assertEquals("Restricted mode", 1, reads(info("a", on = true), restricted = true))
        assertEquals(0, reads(info("a", on = true), restricted = true))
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
