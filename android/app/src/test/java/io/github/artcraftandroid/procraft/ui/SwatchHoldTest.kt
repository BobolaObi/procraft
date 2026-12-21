package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.forgetLanguage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

/** A palette's swatch held opens its menu and changes nothing by itself: the hold took the colour out at once. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class SwatchHoldTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @Before
    fun english() = forgetLanguage()

    private val done = mutableListOf<String>()

    @OptIn(ExperimentalFoundationApi::class)
    private fun hold() {
        val held = HeldSwatch()
        compose.setContent {
            Box(Modifier.offset(100.dp, 300.dp).size(36.dp).testTag("swatch").combinedClickable(onLongClick = { held.hold(3) }) { done += "tap" })
            // (the menu's rows by themselves, not in its popup)
            if (held.open && held.slot == 3) Column { SwatchMenuRows(held, onSet = { done += "set" }, onClear = { done += "clear" }) }
        }
        compose.onNodeWithTag("swatch").performTouchInput { longClick() }
        compose.waitForIdle()
        assertEquals(emptyList<String>(), done)
    }

    @Test
    fun setPutsTheColourInUseThere() {
        hold()
        compose.onNodeWithText("Set to current color").performClick()
        compose.waitForIdle()
        assertEquals(listOf("set"), done)
        compose.onNodeWithText("Clear").assertDoesNotExist()
    }

    @Test
    fun clearTakesTheColourOut() {
        hold()
        compose.onNodeWithText("Clear").performClick()
        compose.waitForIdle()
        assertEquals(listOf("clear"), done)
    }

    /** No hold in the colour panel clears a swatch by itself. */
    @Test
    fun noHoldClears() {
        val panel = File("src/main/java/io/github/artcraftandroid/procraft/ui/ColorPanel.kt").readText()
        assertFalse(Regex("""on(Long|Hold)\w* = \{[^}]*setSwatch""").containsMatchIn(panel))
        assertEquals(3, Regex("""SwatchMenu\(held, slot, onSet""").findAll(panel).count())
    }
}
