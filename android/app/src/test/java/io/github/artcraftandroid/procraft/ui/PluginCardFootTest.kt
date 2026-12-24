package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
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
            Box(Modifier.width(400.dp)) {
                PluginCardFrame(
                    info, folds,
                    onSwitch = { told += "on $it"; info = plugin(it) },
                    onRemove = { told += "remove" },
                    head = { Text(info.name, Modifier.height(40.dp)) },
                ) { Text("its settings", Modifier.height(100.dp)) }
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
    fun turnedOnItStartsFolded() {
        show()
        gear().performClick()
        switch().performClick()
        switch().assertIsOff()
        compose.onNodeWithText("its settings").assertDoesNotExist()
        // off, there is nothing to unfold
        gear().assertIsNotEnabled()
        switch().performClick()
        assertEquals(listOf("on false", "on true"), told)
        compose.onNodeWithText("its settings").assertDoesNotExist()
        gear().assertIsEnabled()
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
    fun keptOffByRestrictedModeItsSwitchDoesNothing() {
        info = plugin(on = false, held = true)
        show()
        switch().assertIsNotEnabled()
        gear().assertIsNotEnabled()
        compose.onNodeWithContentDescription("Remove").assertIsEnabled()
    }
}
