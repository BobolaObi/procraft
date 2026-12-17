package io.github.artcraftandroid.procraftpocket

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Discord: "I can't even share logs ... the option isn't there". Pocket's Help ends with Share log,
 * as the full interface's Help does, where the app keeps a log to hand on.
 */
class PocketHelpLogTest {
    private val dir = "src/main/java/io/github/artcraftandroid/procraftpocket"
    private fun source(name: String) = File("$dir/$name").readText()

    @Test
    fun helpEndsWithShareLogWhereTheAppKeepsALog() {
        val done = mutableListOf<String>()
        val rows = helpRows({ done += "restore" }, { done += "settings" }, { done += "log" })
        assertEquals(listOf(listOf("Restore brush libraries"), listOf("Community", "Handbook", "Advanced settings", "Share log")), rows.map { card -> card.map { it.name } })
        for (row in rows.flatten()) (row as ActionRow.Plain).act()
        assertEquals(listOf("restore", "settings", "log"), done)
        // an app that keeps none has no such row
        assertEquals(listOf("Community", "Handbook", "Advanced settings"), helpRows({}, {}, null)[1].map { it.name })
        val tools = source("PocketTools.kt")
        assertTrue(tools.contains("ActionsTab.Help -> helpRows({ session?.restoreShippedBrushes(); vm.changed() }, settings, shareLog)"))
        assertTrue(tools.contains("{ openAppSettings(context) }, LocalShareLog.current) { add(it) }"))
        assertTrue(source("PocketRoot.kt").contains("LocalShareLog provides shareLog"))
    }

    @Test
    fun theAppSharesItsLogFromHereAsTheFullInterfaceDoes() {
        val app = "../../../android/app/src/main/java/io/github/artcraftandroid/procraft"
        // the same log, share sheet and words as the full interface's Help
        assertTrue(File("$app/PocketActivity.kt").readText().contains("shareLog = { shareLog(this, model.viewModelScope) { model.tell(LOG_NOT_READY) } }"))
        assertTrue(File("$app/ui/ActionsPanel.kt").readText().contains("Act(tr(\"Share log\")) {"))
    }
}
