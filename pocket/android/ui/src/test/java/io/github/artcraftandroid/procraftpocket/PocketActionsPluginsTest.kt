package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * The user: "in 'actions' menu add a plugin section instead of having the plugins section in
 * prefs". Actions has a Plugins tab after Help, the plugins' list in place of rows; Prefs lists no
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

    /** One list under one heading, over every plugin in the order they are kept in; none set apart, none to restore. */
    @Test
    fun theListHasOneHeadingOverEveryPlugin() {
        val list = source("PocketPluginsUi.kt").substringAfter("fun PluginsList(vm: PocketViewModel) {").substringBefore("\n}\n")
        assertEquals(listOf("Installed plugins"), Regex("""SectionHeader\(tr\("([^"]*)"\)\)""").findAll(list).map { it.groupValues[1] }.toList())
        assertTrue(list.indexOf("tr(\"Browse plugins\")") < list.indexOf("SectionHeader(tr("))
        assertTrue(list, list.contains("for (info in vm.plugins.list.filter(matching)) PluginCard(vm, info)"))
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
        for (row in listOf("tr(\"Import\")", "tr(\"Browse plugins\")", "tr(\"Restricted mode\")", "PluginCard(vm, info)")) assertTrue(row, list.contains(row))
    }

    @Test
    fun theStoreOpensOverActionsFromTheTab() {
        val screen = source("PocketCanvasScreen.kt")
        assertTrue(screen.contains("if (panel == Panel.Actions && vm.pluginBrowseOpen) PluginBrowseSheet(vm)"))
        assertTrue(screen.contains("if (panel == Panel.Actions && vm.pluginBrowseOpen) PluginPageSheet(vm)"))
        assertFalse(screen.contains("PluginsSheet("))
        assertTrue(source("PocketPluginsUi.kt").contains("GroupRow(tr(\"Browse plugins\"), onClick = { vm.pluginBrowse.enter(); vm.pluginBrowseOpen = true })"))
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
}
