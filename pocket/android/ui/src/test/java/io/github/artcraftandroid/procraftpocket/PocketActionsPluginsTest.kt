package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.core.PluginAction
import io.github.artcraftandroid.procraft.core.PluginControl
import io.github.artcraftandroid.procraft.core.PluginInfo
import io.github.artcraftandroid.procraft.core.PluginPlace
import io.github.artcraftandroid.procraft.core.PluginSource
import io.github.artcraftandroid.procraft.core.PluginSwitch
import io.github.artcraftandroid.procraft.ui.PluginFolds
import io.github.artcraftandroid.procraft.ui.pluginActs
import io.github.artcraftandroid.procraft.ui.pluginHasSettings
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Plugins are in the Actions menu, not in Prefs. Actions has a Plugins tab after Help, the plugins' list in place of rows; Prefs lists no
 * Plugins row; the store opens over the Actions sheet from the tab, with no page of Prefs under it.
 * (Each tab's name measured in every shipped language: the app's ActionsTabsTest.)
 */
class PocketActionsPluginsTest {
    private val dir = "src/main/java/io/github/artcraftandroid/procraftpocket"
    private fun source(name: String) = File("$dir/$name").readText()

    @Test
    fun theTabsEndWithPluginsAfterHelpEachWithItsIcon() {
        val tabs = ActionsTab.entries
        assertEquals(ActionsTab.Help.ordinal + 1, ActionsTab.Plugins.ordinal)
        assertEquals(ActionsTab.Plugins, tabs.last())
        val icons = source("PocketTools.kt").substringAfter("private val ACTIONS_ICONS = listOf(").substringBefore(")\n")
        assertEquals(tabs.size, icons.split(",").size)
        assertTrue(icons, icons.trim().endsWith("PcIcons.TabHelp, PcIcons.TabPlugins"))
    }

    /** One list under its search, every plugin in the order they are kept in; no heading, none set apart, none to restore. */
    @Test
    fun theListIsUnderItsSearchWithoutAHeading() {
        val list = source("PocketPluginsUi.kt").substringAfter("fun PluginsList(vm: PocketViewModel) {").substringBefore("\n}\n")
        assertFalse(list, list.contains("SectionHeader("))
        assertTrue(list.indexOf("tr(\"Browse plugins\")") < list.indexOf("tr(\"Search installed plugins\")"))
        assertTrue(list, list.contains("for (info in vm.plugins.list.filter(matching)) PluginCard(vm, info, folds)"))
        assertFalse(list, list.contains("Restore"))
    }

    @Test
    fun prefsListsNoPluginsRow() {
        val tools = source("PocketTools.kt")
        val prefs = tools.substringAfter("    ActionsTab.Prefs -> listOfNotNull(").substringBefore("    ActionsTab.Help -> ")
        assertTrue(prefs.contains("tr(\"Delays & Timers\")"))
        assertFalse(prefs, prefs.contains("tr(\"Plugins\")"))
        assertFalse(prefs, prefs.contains("plugins"))
        assertFalse(source("PocketViewModel.kt").contains("pluginsOpen"))
    }

    @Test
    fun thePluginsTabShowsTheListInPlaceOfRows() {
        val tools = source("PocketTools.kt")
        assertTrue(tools.contains("    ActionsTab.Plugins -> emptyList()"))
        val sheet = tools.substringAfter("fun ActionsSheet(").substringBefore("\n}\n")
        assertTrue(sheet, sheet.contains("if (tab == ActionsTab.Plugins) PluginsList(vm)"))
        // the list: Import, the store, Restricted mode and the cards, no sheet of its own
        val list = source("PocketPluginsUi.kt").substringAfter("fun PluginsList(vm: PocketViewModel) {").substringBefore("\n}\n")
        assertFalse(list, list.contains("PocketSheet("))
        for (row in listOf("tr(\"Import\")", "tr(\"Browse plugins\")", "tr(\"Restricted mode\")", "PluginCard(vm, info, folds)")) assertTrue(row, list.contains(row))
    }

    @Test
    fun theStoreOpensOverActionsFromTheTab() {
        val screen = source("PocketCanvasScreen.kt")
        assertTrue(screen.contains("PagePresence(panel == Panel.Actions && vm.pluginBrowse.windowOpen) {"))
        assertFalse(screen.contains("PluginsSheet("))
        assertTrue(source("PocketPluginsUi.kt").contains("GroupRow(tr(\"Browse plugins\"), onClick = { vm.pluginBrowse.openWindow() })"))
    }

    @Test
    fun theSevenShareTheSheetsRowWhereTheyDontFitAsMeasured() {
        for (room in listOf(344.dp, 374.dp, 420.dp, 509.dp, 700.dp)) {
            val across = actionsTabs(room)
            val row = 16.dp + across.pitch * 6 + across.width
            assertTrue("$room: ${across.width}", across.width <= PocketSize.ActionsTabWidth)
            // 4 apart, as measured, or wider
            assertTrue("$room", across.pitch - across.width >= PocketSize.ActionsTabPitch - PocketSize.ActionsTabWidth - 0.01.dp)
            // ending 16 in from the right: the row never scrolls
            assertTrue("$room: $row", row <= room - 16.dp + 0.01.dp)
            assertEquals("$room", (room - 16.dp).value, row.value, 0.01f)
        }
        // where they fit, as measured
        assertEquals(PocketSize.ActionsTabWidth, actionsTabs(509.dp).width)
    }

    private fun plugin(on: Boolean, problem: String? = null, settings: Boolean = true) = PluginInfo(
        id = "one", name = "One", description = "", source = PluginSource.FILE, holds = emptyList(), version = "1.0.0",
        publisher = "", experimental = false, on = on, onKey = "one.on", problem = problem,
        controls = if (settings) listOf(PluginControl.Switch(PluginSwitch("one.setting", "Its setting", on = false, starts = false))) else emptyList(),
        brushControls = emptyList(), actions = emptyList(), kinds = emptyList(), layerKinds = emptyList(),
        permissions = emptyList(), features = emptyList(), top = emptyList(), api = 0u,
    )

    /** Folded as the list opens; its gear unfolds them, on or off or with something the matter with it, and its switch opens them as it goes on and closes them as it goes off. */
    @Test
    fun aPluginsSettingsOpenByItsGearAndGoWithItsSwitch() {
        val folds = PluginFolds()
        val on = plugin(on = true)
        assertFalse(folds.shows(on))
        folds.flip(on)
        assertTrue(folds.shows(on))
        assertTrue(folds.shows(plugin(on = false)))
        assertTrue(folds.shows(plugin(on = true, problem = "stopped")))
        folds.flip(plugin(on = false))
        assertFalse(folds.shows(on))
        folds.flip(plugin(on = false))
        assertTrue(folds.shows(on))
        // switched off they close, on they open, whichever way they were; the gear goes on from there
        folds.switched(on, false)
        assertFalse(folds.shows(on))
        for (n in 0..1) {
            folds.switched(on, true)
            assertTrue(folds.shows(on))
        }
        folds.flip(on)
        assertFalse(folds.shows(on))
        // settings it has only once it runs show as they come
        folds.switched(plugin(on = false, settings = false), true)
        assertFalse(folds.shows(plugin(on = true, settings = false)))
        assertTrue(folds.shows(on))
        // nothing to unfold: with no settings
        assertFalse(folds.shows(plugin(on = true, settings = false)))
        assertFalse(pluginHasSettings(plugin(on = true, settings = false)))
        assertTrue(pluginHasSettings(plugin(on = false)))
    }

    /** What a plugin does when tapped is on its card on or off, and runs only while it is on and well. */
    @Test
    fun aPluginsActionsAreFaintUntilItIsOn() {
        val go = PluginAction("one.go", "Go", PluginPlace.CARD)
        for (on in listOf(true, false)) {
            val info = plugin(on = on).copy(actions = listOf(go))
            assertEquals(listOf(go), cardActions(info))
            assertEquals(on, pluginActs(info))
        }
        assertFalse(pluginActs(plugin(on = true, problem = "stopped")))
        val card = source("PocketPluginsUi.kt").substringAfter("private fun PluginCard(").substringBefore("\n}\n")
        assertTrue(card, card.contains("GroupRow(a.label, enabled = pluginActs(shown), onClick = { vm.runPluginAction(a.key) }) {}"))
    }

    /** The card's foot has a trash button that asks, a switch and a gear, no word buttons. */
    @Test
    fun aCardsFootHasATrashASwitchAndAGear() {
        val ui = source("PocketPluginsUi.kt")
        val card = ui.substringAfter("private fun PluginCard(").substringBefore("\n}\n")
        assertTrue(card, card.contains("onRemove = { askRemovePlugin(vm, info) }") && card.contains("onSwitch = { vm.plugins.setOn(info, it) }"))
        assertTrue(card, card.contains("Folding(folds.shows(info), info)"))
        assertFalse(card, card.contains("tr(\"Remove\")"))
        val foot = ui.substringAfter("internal fun PluginCardFoot(").substringBefore("\n}\n")
        val order = listOf("FootButton(PcIcons.CardTrash, tr(\"Remove\")", "PocketSwitch(info.on, enabled = !info.heldBack", "FootButton(PcIcons.Gear, tr(\"Settings\")").map(foot::indexOf)
        assertTrue("$order", order.all { it >= 0 } && order == order.sorted())
    }

    /** Every slider row of a plugin's goes back to its start as its knob is tapped twice, one with none ignores it. */
    @Test
    fun aPluginsSliderGoesBackToItsStart() {
        assertTrue(source("PocketPluginsUi.kt").contains("onReset = { s.resetsTo?.let(set) }"))
        val row = source("PocketSheet.kt").substringAfter("fun SliderRow(").substringBefore("\n}\n")
        assertTrue(row, row.contains("detectKnobTaps(") && row.contains("onReset"))
    }
}
