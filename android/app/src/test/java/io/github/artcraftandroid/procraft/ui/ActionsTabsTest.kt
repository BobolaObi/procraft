package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.forgetLanguage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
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

/**
 * The user: "in 'actions' menu add a plugin section instead of having the plugins section in
 * prefs". The Actions panel has a Plugins tab after Help, its list in place of rows (the store
 * reached from it); Prefs lists no Plugins row; the way back from the store lands on the tab. The
 * panel keeps its measured width: the seven tabs share the row, so each name is measured to fit its
 * tab in every language the app ships, drawn smaller where it must be, never cut or wrapped.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ActionsTabsTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @Before
    fun english() = forgetLanguage()

    private fun source(path: String) = File("src/main/java/io/github/artcraftandroid/procraft/$path").readText()

    @Test
    fun theTabRowHasPluginsAfterHelp() {
        val names = ActionsTabs.map { it.label }
        assertEquals(listOf("Add", "Canvas", "Share", "Video", "Prefs", "Help", "Plugins"), names)
        assertEquals(names.indexOf("Help") + 1, PLUGINS_TAB)
        assertSame(PcIcons.TabPlugins, ActionsTabs[PLUGINS_TAB].icon)
        assertEquals(listOf("Add", "Canvas", "Share", "3D", "Prefs", "Help", "Plugins"), ModelActionsTabs.map { it.label })
        // the row the six had (54 wide, 10 apart, from 10 in), shared evenly by the seven
        assertEquals(10f, ActionsTabRow.Start.value, 0f)
        assertEquals(54f * 6 + 10f * 5, ActionsTabRow.Width.value, 0f)
        assertEquals(374f / 7, ActionsTabRow.tab(7).value, 0.001f)
        assertEquals(374f / 7 - 4f, ActionsTabRow.labelRoom(7).value, 0.001f)
        // drawn by the row, each tab a share of it
        val panel = source("ui/ActionsPanel.kt")
        assertTrue(panel.contains("Row(Modifier.padding(start = ActionsTabRow.Start).width(ActionsTabRow.Width).height(60.dp)) {"))
        assertTrue(panel.contains("Box(Modifier.weight(1f).fillMaxHeight().clickable(touch, indication = null) { vm.actionsTab = i }) {"))
        assertTrue(panel.contains("ActionsTabLabel(tab.label, if (lit) Pc.Text else Pc.TabIdle, room,"))
    }

    @Test
    fun prefsListsNoPluginsRow() {
        val panel = source("ui/ActionsPanel.kt")
        val prefs = panel.substringAfter("        4 -> listOfNotNull(").substringBefore("        PLUGINS_TAB -> emptyList()")
        assertTrue(prefs.contains("Act(tr(\"Gesture controls\"))"))
        assertFalse(prefs, prefs.contains("tr(\"Plugins\")"))
        assertFalse(prefs, prefs.contains("ActionsPage.PLUGIN"))
        // no page of its own behind a row: the tab is the way in
        assertEquals(listOf("TABS", "PRESSURE", "CURSOR", "PEN_BUTTONS", "PLUGIN_BROWSE", "PLUGIN_PAGE"), ActionsPage.entries.map { it.name })
    }

    @Test
    fun thePluginsTabShowsTheListInPlaceOfRows() {
        val panel = source("ui/ActionsPanel.kt")
        // no rows of its own: its list, and Import beside the title while it shows
        assertTrue(panel.contains("        PLUGINS_TAB -> emptyList()"))
        val list = panel.substringAfter("// the Plugins tab: its list in place of rows").substringBefore("return@Column")
        assertTrue(list, list.contains("if (shownTab == PLUGINS_TAB) {") && list.contains("PluginList(vm, "))
        assertTrue(list, list.contains("{ page = ActionsPage.PLUGIN_BROWSE }"))
        val title = panel.substringAfter("// on the Plugins tab, a plugin file brought in").substringBefore("Row(Modifier.padding(start = ActionsTabRow.Start)")
        assertTrue(title, title.contains("if (shownTab == PLUGINS_TAB) {") && title.contains("pluginImporter.launch(") && title.contains("tr(\"Import\")"))
        // the list reads the plugins as it comes in, as the page did
        val body = panel.substringAfter("private fun PluginList(").substringBefore("val shown = vm.pluginList")
        assertTrue(body.contains("LaunchedEffect(Unit) { vm.readPlugins() }"))
    }

    @Test
    fun everyWayIntoThePluginsLandsOnTheTab() {
        // a plugin's page goes back to the store, the store to the tabs
        assertEquals(ActionsPage.PLUGIN_BROWSE, backFrom(ActionsPage.PLUGIN_PAGE))
        assertEquals(ActionsPage.TABS, backFrom(ActionsPage.PLUGIN_BROWSE))
        // and the store's back chooses the Plugins tab
        val panel = source("ui/ActionsPanel.kt")
        val back = panel.substringAfter("fun backToPlugins() {").substringBefore("    }")
        assertTrue(back, back.contains("vm.actionsTab = PLUGINS_TAB") && back.contains("page = backFrom(ActionsPage.PLUGIN_BROWSE)"))
        assertTrue(panel.contains("PluginBrowsePage(vm.pluginBrowse, onBack = ::backToPlugins)"))
        // the words that send people there name the tab (the core's message, and each catalog's)
        val core = File("../../crates/core/src/brush_files.rs").readText()
        assertTrue(core.contains("crate::tr(\"Turn on ibisPaint brushes in Actions › Plugins to use their original settings.\")"))
        for (catalog in catalogFiles()) assertFalse(catalog.name, catalog.readText().contains("in Prefs › Plugins"))
        assertFalse(core.contains("Prefs › Plugins"))
    }

    /** The core's catalogs of the languages the app ships (crates/core/src/i18n), each with its language's tag. */
    private fun catalogFiles(): List<File> =
        File("../../crates/core/src/i18n").listFiles().orEmpty().filter { it.extension == "rs" && it.name != "brush_names.rs" }.sortedBy { it.name }

    /** Each shipped language's tag and its words for [sources]: English's own, then each catalog's (`check_i18n.py` pairs their tags and files). */
    private fun shippedWords(sources: List<String>): List<Pair<String, List<String>>> {
        val tags = Regex("\"([A-Za-z-]+)\": \"([a-z_]+)\",").findAll(File("../../tools/check_i18n.py").readText().substringAfter("APP_CATALOGS = {").substringBefore("}"))
            .associate { it.groupValues[2] to it.groupValues[1] }
        val catalogs = catalogFiles()
        assertTrue("${catalogs.size} catalogs", catalogs.size >= 27)
        return listOf("en" to sources) + catalogs.map { file ->
            val text = file.readText()
            val tag = tags[file.nameWithoutExtension] ?: error("${file.name}: no language tag in check_i18n.py")
            tag to sources.map { source ->
                Regex("\\(\"${Regex.escape(source)}\", \"((?:[^\"\\\\]|\\\\.)*)\"\\)").find(text)?.groupValues?.get(1) ?: error("${file.name} has no \"$source\"")
            }
        }
    }

    /** What a tab's name came out as: its language, the word, the size it was drawn at and whether it fits [room] whole. */
    private class Laid(val tag: String, val word: String, val result: TextLayoutResult, val room: Float) {
        val size get() = result.layoutInput.style.fontSize.value
        val fits get() = !result.hasVisualOverflow && !result.didOverflowWidth && result.lineCount == 1 && result.size.width <= room + 0.5f
    }

    /**
     * Every shipped language's [words] laid out by [label] in its tab's [room], as the interface
     * styles them ([style], by the language's tag): what each came out as.
     */
    private fun layOut(
        words: List<Pair<String, List<String>>>,
        room: Dp,
        style: @androidx.compose.runtime.Composable (String, @androidx.compose.runtime.Composable () -> Unit) -> Unit,
        label: @androidx.compose.runtime.Composable (String, Dp, (TextLayoutResult) -> Unit) -> Unit,
    ): List<Laid> {
        val laid = mutableMapOf<Pair<String, String>, TextLayoutResult>()
        var roomPx = 0f
        compose.setContent {
            val density = LocalDensity.current
            roomPx = with(density) { room.toPx() }
            CompositionLocalProvider(LocalDensity provides Density(density.density, 1f)) {
                Column(Modifier.verticalScroll(rememberScrollState())) {
                    for ((tag, all) in words) style(tag) {
                        for (word in all) Box(Modifier.width(room + 8.dp)) { label(word, room) { laid[tag to word] = it } }
                    }
                }
            }
        }
        compose.waitForIdle()
        return words.flatMap { (tag, all) -> all.map { word -> Laid(tag, word, laid[tag to word] ?: error("$tag $word not laid out"), roomPx) } }
    }

    /** The fonts the test draws with have every word's letters: a missing one would measure as nothing. */
    private fun assertDrawable(words: List<Pair<String, List<String>>>) {
        val paint = android.graphics.Paint()
        // the letters themselves: marks and joiners go with them
        val apart = setOf(Character.NON_SPACING_MARK, Character.COMBINING_SPACING_MARK, Character.ENCLOSING_MARK, Character.FORMAT, Character.SPACE_SEPARATOR)
        for ((tag, all) in words) for (word in all) {
            for (letter in word.codePoints().toArray().filter { Character.getType(it).toByte() !in apart }) {
                assertTrue("$tag: no font here for ${String(Character.toChars(letter))} of $word", paint.hasGlyph(String(Character.toChars(letter))))
            }
        }
    }

    @Test
    fun everyTabsNameFitsItsTabInEveryShippedLanguage() {
        val sources = (ActionsTabs + ModelActionsTabs).map { it.label }.distinct()
        val words = shippedWords(sources)
        assertDrawable(words)
        val room = ActionsTabRow.labelRoom(ActionsTabs.size)
        val laid = layOut(
            words,
            room,
            style = { tag, content ->
                val assets = LocalContext.current.assets
                val text = remember(tag) { interfaceTextStyle(assets, takesTracking(tag)) }
                CompositionLocalProvider(LocalTextStyle provides text, content = content)
            },
            label = { word, at, done -> ActionsTabLabel(word, Color.White, at, onTextLayout = done) },
        )
        report("Full", laid)
        for (l in laid) {
            assertTrue("${l.tag} ${l.word}: ${l.result.size.width} px in ${l.room} at ${l.size}", l.fits)
            assertTrue("${l.tag} ${l.word}: ${l.size}", l.size in ActionsTabRow.LabelLeast.value..ActionsTabRow.LabelMost.value)
        }
        // English stays at its full size; a long word is drawn smaller, just enough to fit
        for (l in laid.filter { it.tag == "en" && it.word != "3D" }) assertEquals(l.word, ActionsTabRow.LabelMost.value, l.size, 0f)
        assertTrue("some words need it", laid.any { it.size < ActionsTabRow.LabelMost.value })
    }

    @Test
    fun everyPocketTabsNameFitsItsTabInEveryShippedLanguage() {
        val sources = io.github.artcraftandroid.procraftpocket.ActionsTab.entries.map { it.label }
        assertEquals("Plugins", sources.last())
        val words = shippedWords(sources)
        assertDrawable(words)
        // the narrowest sheet a phone gives it: a 360 phone's, 8 in from each side
        val across = io.github.artcraftandroid.procraftpocket.actionsTabs(344.dp)
        val room = io.github.artcraftandroid.procraftpocket.actionsTabLabelRoom(across.width)
        val laid = layOut(
            words,
            room,
            style = { _, content -> MaterialTheme(typography = io.github.artcraftandroid.procraftpocket.PocketTypography, content = content) },
            label = { word, at, done -> io.github.artcraftandroid.procraftpocket.ActionsTabName(word, Color.White, at, onTextLayout = done) },
        )
        report("Pocket", laid)
        for (l in laid) {
            assertTrue("${l.tag} ${l.word}: ${l.result.size.width} px in ${l.room} at ${l.size}", l.fits)
            assertTrue(
                "${l.tag} ${l.word}: ${l.size}",
                l.size in io.github.artcraftandroid.procraftpocket.ACTIONS_TAB_LABEL_LEAST.value..io.github.artcraftandroid.procraftpocket.ACTIONS_TAB_LABEL_MOST.value,
            )
        }
        assertTrue(laid.any { it.size < io.github.artcraftandroid.procraftpocket.ACTIONS_TAB_LABEL_MOST.value })
    }

    /** The sizes each language's names came out at, the smallest first: for the report. */
    private fun report(what: String, laid: List<Laid>) {
        val smallest = laid.groupBy { it.tag }.map { (tag, all) -> all.minBy { it.size }.let { "$tag ${String.format(java.util.Locale.ROOT, "%.2f", it.size)} (${it.word})" } }
        println("$what tab names, each language's smallest: " + smallest.sortedBy { it.substringAfter(' ').substringBefore(' ').toFloat() }.joinToString("; "))
    }
}
