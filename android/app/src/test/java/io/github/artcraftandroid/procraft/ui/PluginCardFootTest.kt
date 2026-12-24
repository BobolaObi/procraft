package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.PluginControl
import io.github.artcraftandroid.procraft.core.PluginInfo
import io.github.artcraftandroid.procraft.core.PluginSource
import io.github.artcraftandroid.procraft.core.PluginSwitch
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** A plugin's card: its settings folded until its gear is tapped, and its trash, switch and gear doing what they show. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w1280dp-h800dp-mdpi")
class PluginCardFootTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private val setting = PluginControl.Switch(PluginSwitch("one.setting", "Its setting", on = false, starts = false))

    private fun plugin(on: Boolean, settings: Boolean = true, held: Boolean = false) = PluginInfo(
        id = "one", name = "One", description = "", source = PluginSource.FILE, holds = emptyList(), version = "1.0.0",
        publisher = "", experimental = false, on = on, onKey = "one.on", problem = if (held) "held back" else null,
        controls = if (settings) listOf(setting) else emptyList(), brushControls = emptyList(), actions = emptyList(),
        kinds = emptyList(), layerKinds = emptyList(), permissions = emptyList(), features = emptyList(), top = emptyList(),
        api = 0u, heldBack = held,
    )

    private var info by mutableStateOf(plugin(on = true))
    private val told = mutableListOf<String>()

    private fun show() = compose.setContent {
        val folds = androidx.compose.runtime.remember { PluginFolds() }
        ProCraftTheme {
            Box(Modifier.width(400.dp).testTag("card")) {
                PluginCardFrame(
                    info, folds,
                    onSwitch = { told += "on $it"; info = plugin(it) },
                    onRemove = { told += "remove" },
                    head = { Text(info.name, Modifier.height(40.dp)) },
                ) { shown ->
                    Text("its settings", Modifier.height(100.dp).clickable { told += "set" })
                    PluginActionRow("Go", pluginActs(shown)) { told += "go" }
                }
            }
        }
    }

    private fun gear() = compose.onNodeWithContentDescription("Settings")
    private fun switch() = compose.onNodeWithContentDescription("One")

    @Test
    fun itsSettingsAreFoldedUntilTheGearIsTapped() {
        show()
        switch().assertIsOn()
        compose.onNodeWithText("its settings").assertDoesNotExist()
        gear().performClick()
        compose.onNodeWithText("its settings").assertExists()
        gear().performClick()
        compose.onNodeWithText("its settings").assertDoesNotExist()
        assertTrue("$told", told.isEmpty())
    }

    @Test
    fun theyUnfoldSmoothly() {
        show()
        compose.waitForIdle()
        compose.mainClock.autoAdvance = false
        gear().performClick()
        compose.runOnUiThread { Snapshot.sendApplyNotifications() }
        compose.mainClock.advanceTimeBy(FOLD_MS / 2L)
        val card = { compose.onNodeWithText("its settings").fetchSemanticsNode().boundsInWindow.height }
        val half = card()
        assertTrue("$half", half > 5f && half < 95f)
        compose.mainClock.advanceTimeBy(FOLD_MS.toLong())
        assertEquals(100f, card())
    }

    @Test
    fun itsSettingsOpenAsItIsSwitchedOnAndCloseAsItIsSwitchedOff() {
        info = plugin(on = false)
        show()
        switch().performClick()
        compose.onNodeWithText("its settings").assertExists()
        switch().performClick()
        compose.onNodeWithText("its settings").assertDoesNotExist()
        // off, its gear opens them all the same, and they stay as it is switched on
        switch().assertIsOff()
        gear().assertIsEnabled().performClick()
        compose.onNodeWithText("its settings").assertExists()
        switch().performClick()
        compose.onNodeWithText("its settings").assertExists()
        // on, its gear closes them; off, they stay closed
        gear().performClick()
        compose.onNodeWithText("its settings").assertDoesNotExist()
        switch().performClick()
        compose.onNodeWithText("its settings").assertDoesNotExist()
        assertEquals(listOf("on true", "on false", "on true", "on false"), told)
    }

    /** Off, what keeps a setting works and what the plugin does when tapped doesn't, in the same place as when it is on. */
    @Test
    fun offItsSettingsAreSetButItsActionsDoNothing() {
        info = plugin(on = false)
        show()
        gear().performClick()
        val go = compose.onNodeWithText("Go")
        val place = go.fetchSemanticsNode().boundsInWindow
        go.assertIsNotEnabled().performClick()
        compose.onNodeWithText("its settings").performClick()
        assertEquals(listOf("set"), told)
        switch().performClick()
        assertEquals(place, go.fetchSemanticsNode().boundsInWindow)
        go.assertIsEnabled().performClick()
        assertEquals(listOf("set", "on true", "go"), told)
    }

    /** The bin's picture starts where the card's words do (16 in) and the gear's ends as far from the other edge, each in a button of 44. */
    @Test
    fun itsPicturesLineUpWithItsWords() {
        show()
        val card = compose.onNodeWithTag("card").fetchSemanticsNode().boundsInWindow
        val bin = compose.onNodeWithContentDescription("Remove").fetchSemanticsNode().boundsInWindow
        val gear = gear().fetchSemanticsNode().boundsInWindow
        assertEquals(listOf(44f, 44f, 44f, 44f), listOf(bin.width, bin.height, gear.width, gear.height))
        // (its ink 3 into its picture, the gear's 2.5 from its end; laid out on whole pixels)
        assertEquals(16f, bin.left - card.left + 10f + 3f, 0.51f)
        assertEquals(16f, card.right - gear.right + 10f + 2.5f, 0.51f)
    }

    @Test
    fun theTrashAsksToRemoveItAndNoWordButtonsAreLeft() {
        show()
        compose.onNodeWithContentDescription("Remove").performClick()
        assertEquals(listOf("remove"), told)
        for (gone in listOf("Turn on", "Turn off", "Remove")) compose.onNodeWithText(gone).assertDoesNotExist()
    }

    @Test
    fun withNoSettingsThereIsNoGear() {
        info = plugin(on = true, settings = false)
        show()
        gear().assertDoesNotExist()
    }

    @Test
    fun keptOffByRestrictedModeItsSwitchDoesNothingButItsGearOpens() {
        info = plugin(on = false, held = true)
        show()
        switch().assertIsNotEnabled()
        gear().assertIsEnabled().performClick()
        compose.onNodeWithText("its settings").assertExists()
        compose.onNodeWithText("Go").assertIsNotEnabled()
        compose.onNodeWithContentDescription("Remove").assertIsEnabled()
    }
}
