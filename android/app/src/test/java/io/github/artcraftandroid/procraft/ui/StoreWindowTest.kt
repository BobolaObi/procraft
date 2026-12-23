package io.github.artcraftandroid.procraft.ui

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.click
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.canvas.PluginBrowse
import io.github.artcraftandroid.procraft.core.PluginRegistryInterface
import io.github.artcraftandroid.procraft.core.ReadmeBlock
import io.github.artcraftandroid.procraft.core.ReadmeRun
import io.github.artcraftandroid.procraft.core.RegistryCard
import io.github.artcraftandroid.procraft.core.RegistryLine
import io.github.artcraftandroid.procraft.core.RegistryList
import io.github.artcraftandroid.procraft.core.RegistryPage
import io.github.artcraftandroid.procraft.core.RegistryShow
import io.github.artcraftandroid.procraft.core.RegistrySort
import io.github.artcraftandroid.procraft.core.StoreWindowPlace
import io.github.artcraftandroid.procraft.forgetLanguage
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import java.lang.reflect.Proxy

/**
 * Browse plugins' window: its cards across, a plugin's page beside the list or in its place, what is kept as the tablet
 * is turned, each way it closes, and nothing under it touched. PROCRAFT_DUMP (a folder) keeps what it looks like.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w1280dp-h1280dp-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class StoreWindowTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @Before
    fun english() = forgetLanguage()

    private val does = listOf(
        "Adds five brush tools.", "Grids to draw on, square or isometric, in any colour, as fine as you like and kept with each canvas you open.",
        "Uses ibis brushes with their own settings.",
    )

    private fun card(i: Int) = RegistryCard(
        id = "p$i", name = "Plugin $i", author = "Jane", authorLine = "By Jane", description = does[i % 3], repo = "jane/p$i",
        downloads = 4321uL, downloadsCount = null, downloadsText = null, updatedText = "Updated 3 days ago", tags = emptyList(),
        installed = if (i == 2 || i == 4) "1.0.0" else null, update = i == 4, badge = null,
    )

    private val all = (0 until 40).map(::card)
    private var query = ""
    private var order = RegistrySort.UPDATED

    private fun list() = all.filter { query in it.name }.let {
        RegistryList(cards = it, summary = "Showing ${it.size} plugins", note = null, empty = "No plugins found.", updates = 1u, query = query, sort = order, show = RegistryShow.ALL)
    }

    private fun page(id: String) = RegistryPage(
        card = all.first { it.id == id }, versionLine = RegistryLine("Version: ", "1.0.25"), authorLine = RegistryLine("By ", "Jane"), authorUrl = "https://example.com/jane",
        repoLine = RegistryLine("Repository: ", "https://github.com/jane/$id"), repoUrl = "https://github.com/jane/$id", updatedLine = RegistryLine("Last update: ", "3 days ago"),
        restrictedNote = null,
        readme = listOf(
            ReadmeBlock.Heading(1u.toUByte(), listOf(ReadmeRun("Readme of $id"))),
            ReadmeBlock.Paragraph(listOf(ReadmeRun("It adds tools to the canvas, each with its own settings. ".repeat(8)))),
        ),
        notes = emptyList(), note = null,
    )

    private val browse = PluginBrowse(
        Proxy.newProxyInstance(PluginRegistryInterface::class.java.classLoader, arrayOf(PluginRegistryInterface::class.java)) { _, m, args ->
            when (m.name) {
                "search" -> { query = args[0] as String; list() }
                "list", "comeBack", "refresh", "show" -> list()
                "sortBy" -> { order = args[0] as RegistrySort; list() }
                "page", "loadPage" -> page(args[0] as String)
                else -> null
            }
        } as PluginRegistryInterface,
        CoroutineScope(Dispatchers.Unconfined), tell = {}, offered = {}, installed = {}, keepOff = { true }, io = Dispatchers.Unconfined,
    )

    /** As the core lays it out (its own tests say so), which isn't here. */
    private val core = StoreWindowCore(
        place = { w, h, open ->
            val narrow = w < 700f
            val width = if (narrow) w else w * 0.92f
            val beside = if (!open) width else if (narrow) 0f else width * 0.3f
            StoreWindowPlace(narrow, width, if (narrow) h else h * 0.92f, beside, if (open) width - beside else 0f, 720f, ((beside - 12f) / 312f).toInt().coerceAtLeast(1).toUInt(), beside >= 760f, true)
        },
        row = { first, chosen, columns -> (chosen?.takeIf { it > first + 2u }?.minus(1u) ?: first) / columns },
        sorts = { listOf(RegistrySort.UPDATED to "Recently updated", RegistrySort.LISTED to "Recently listed", RegistrySort.NAME to "Name") },
        shows = { listOf("All", "Installed only", "Not installed") },
    )

    private var size by mutableStateOf(DpSize(1280.dp, 800.dp))
    private var under = 0
    private var removed: String? = null

    private fun open() {
        browse.openWindow()
        compose.setContent {
            Box(Modifier.size(size)) {
                // the canvas
                Box(Modifier.fillMaxSize().background(androidx.compose.ui.graphics.Color.White).pointerInput(Unit) { awaitEachGesture { awaitFirstDown(requireUnconsumed = false); under++ } })
                if (browse.windowOpen) StoreWindow(browse, storeWindowLook(), StoreWindowMoves(turn = { Motion.panelPage(it) }), onRemove = { removed = it }, core = core)
            }
        }
        compose.waitForIdle()
    }

    private fun turn(width: Int, height: Int) {
        size = DpSize(width.dp, height.dp)
        compose.waitForIdle()
    }

    /** [text] in the list or the page. */
    private fun at(pane: String, text: String): SemanticsNodeInteraction = compose.onNode(hasText(text) and hasAnyAncestor(hasTestTag(pane)))

    private fun SemanticsNodeInteraction.left() = getUnclippedBoundsInRoot().left
    private fun SemanticsNodeInteraction.top() = getUnclippedBoundsInRoot().top

    private fun back() {
        compose.runOnUiThread { compose.activity.onBackPressedDispatcher.onBackPressed() }
        compose.waitForIdle()
    }

    @Test
    fun theCardsGoThreeAcrossARowAsTallAsItsTallestAndTheControlsInOneRow() {
        open()
        val (a, b, c, next) = listOf("Plugin 0", "Plugin 1", "Plugin 2", "Plugin 3").map { at("store-list", it) }
        assertEquals(a.top(), b.top())
        assertEquals(b.top(), c.top())
        assertTrue(a.left() < b.left() && b.left() < c.left())
        assertEquals(a.left(), next.left())
        assertTrue(next.top() > a.top())
        // the whole card is one node to tap: as tall in the whole row
        assertEquals(1, listOf(a, b, c).map { it.getUnclippedBoundsInRoot().let { r -> r.bottom - r.top } }.toSet().size)
        assertEquals(compose.onNodeWithText("Sort by").top(), compose.onNodeWithText("Show").top())
        compose.onNodeWithText("Showing 40 plugins").assertIsDisplayed()
        compose.onNodeWithTag("store-page").assertDoesNotExist()
    }

    @Test
    fun aCardTappedShowsItsPageBesideTheListAndTheArrowReturnsToAllOfIt() {
        open()
        compose.onNodeWithTag("store-list").performScrollToIndex(3)
        at("store-list", "Plugin 11").performClick()
        compose.waitForIdle()
        at("store-page", "Readme of p11").assertExists()
        // the list in one column, the chosen card in it, still searchable
        at("store-list", "Plugin 11").assertIsDisplayed()
        compose.onNodeWithTag("store-search").performTextInput("Plugin 1")
        compose.waitForIdle()
        at("store-page", "Readme of p11").assertExists()
        val (one, ten) = at("store-list", "Plugin 1") to at("store-list", "Plugin 10")
        assertEquals(one.left(), ten.left())
        at("store-list", "Plugin 1").performClick()
        compose.waitForIdle()
        at("store-page", "Readme of p1").assertExists()
        compose.onNodeWithContentDescription("Back").performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("store-page").assertDoesNotExist()
        assertTrue(at("store-list", "Plugin 1").left() < at("store-list", "Plugin 10").left())
        assertEquals("Plugin 1", browse.query)
        assertTrue(browse.windowOpen)
    }

    @Test
    fun theListIsWhereItWasOnceBackFromAPage() {
        open()
        compose.onNodeWithTag("store-list").performScrollToIndex(5)
        compose.waitForIdle()
        val before = at("store-list", "Plugin 15").top()
        at("store-list", "Plugin 17").performClick()
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Back").performClick()
        compose.waitForIdle()
        assertEquals(before, at("store-list", "Plugin 15").top())
    }

    @Test
    fun turnedOrMadeNarrowItKeepsThePluginAndTheSearch() {
        open()
        compose.onNodeWithTag("store-search").performTextInput("Plugin 3")
        at("store-list", "Plugin 31").performClick()
        turn(600, 1000)
        // one at a time: the page, then the list
        at("store-page", "Readme of p31").assertExists()
        compose.onNodeWithTag("store-list").assertDoesNotExist()
        turn(1280, 800)
        at("store-page", "Readme of p31").assertExists()
        at("store-list", "Plugin 31").assertIsDisplayed()
        turn(600, 1000)
        back()
        compose.onNodeWithTag("store-page").assertDoesNotExist()
        at("store-list", "Plugin 31").assertIsDisplayed()
        assertEquals("Plugin 3", browse.query)
        assertTrue(browse.windowOpen)
        back()
        assertFalse(browse.windowOpen)
    }

    @Test
    fun theCrossBackAndATapBesideItCloseItAndNothingUnderItIsTouched() {
        open()
        // on the window, on its cards' gaps, on its head: it stays, and the canvas feels nothing
        for (at in listOf(Offset(640f, 60f), Offset(60f, 400f), Offset(640f, 700f))) compose.onNodeWithTag("store-dim").performTouchInput { down(at); moveBy(Offset(0f, 3f)); up() }
        compose.waitForIdle()
        assertTrue(browse.windowOpen)
        browse.closePage()
        compose.onNodeWithTag("store-dim").performTouchInput { click(Offset(10f, 400f)) }
        compose.waitForIdle()
        assertFalse(browse.windowOpen)
        compose.runOnUiThread { browse.openWindow() }
        compose.waitForIdle()
        compose.onNodeWithContentDescription("Close").performClick()
        compose.waitForIdle()
        assertFalse(browse.windowOpen)
        compose.runOnUiThread { browse.openWindow(); browse.openPage("p5") }
        compose.waitForIdle()
        back()
        assertTrue(browse.windowOpen && browse.page == null)
        back()
        assertFalse(browse.windowOpen)
        assertEquals(0, under)
        // closed on a page, it opens on the list again
        compose.runOnUiThread { browse.openWindow(); browse.openPage("p5") }
        compose.waitForIdle()
        compose.runOnUiThread { browse.closeWindow() }
        compose.waitForIdle()
        assertNull(browse.page)
    }

    /** The core leaves an order out for now: the one picked is still the one meant, not the one at its place in all of them. */
    @Test
    fun theOrderPickedIsTheOneItGoesBy() {
        open()
        compose.onNodeWithText("Sort by").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Recently listed").performClick()
        compose.waitForIdle()
        assertEquals(RegistrySort.LISTED, browse.sort)
        compose.onNodeWithText("Recently listed").assertIsDisplayed()
    }

    @Test
    fun aChoiceComesUpOverTheWindowAndATapBesideItOnlyClosesIt() {
        open()
        compose.onNodeWithText("Show").performClick()
        compose.waitForIdle()
        compose.onNodeWithText("Not installed").assertIsDisplayed()
        compose.onNodeWithTag("store-dim").performTouchInput { click(Offset(100f, 600f)) }
        compose.waitForIdle()
        compose.onNodeWithText("Not installed").assertDoesNotExist()
        assertTrue(browse.windowOpen && browse.page == null)
    }

    @Test
    fun drawn() {
        val out = System.getenv("PROCRAFT_DUMP") ?: return
        open()
        File(out).mkdirs()
        for ((name, light, id) in listOf(Triple("list", false, null), Triple("page", false, "p4"), Triple("light", true, null), Triple("light-page", true, "p4"), Triple("narrow", false, null), Triple("narrow-page", false, "p4"))) {
            compose.runOnUiThread {
                Pc.light = light
                if (id == null) browse.closePage() else browse.openPage(id)
            }
            if (name.startsWith("narrow")) turn(412, 900) else turn(1280, 800)
            compose.mainClock.advanceTimeBy(1000)
            compose.waitForIdle()
            val view = compose.activity.window.decorView
            val drawn = Bitmap.createBitmap(size.width.value.toInt(), size.height.value.toInt(), Bitmap.Config.ARGB_8888)
            compose.runOnUiThread { view.draw(Canvas(drawn)) }
            File(out, "window-$name.png").outputStream().use { drawn.compress(Bitmap.CompressFormat.PNG, 100, it) }
        }
        compose.runOnUiThread { Pc.light = false }
    }
}
