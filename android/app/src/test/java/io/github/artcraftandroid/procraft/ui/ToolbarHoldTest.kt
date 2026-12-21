package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

/** A floating toolbar's button held does its hold (Clear and Reset leave their tools), and is not tapped with it. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class ToolbarHoldTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private val done = mutableListOf<String>()

    /** The button by itself. */
    private fun show(enabled: Boolean) = compose.setContent {
        ToolbarButton(PcIcons.TransformReset, "Reset", enabled = enabled, iconSize = 44.dp, onHold = { done += "hold" }) { done += "tap" }
    }

    @Test
    fun aHoldIsNoTap() {
        show(enabled = true)
        val button = compose.onNodeWithText("Reset")
        button.performTouchInput { longClick() }
        compose.waitForIdle()
        assertEquals(listOf("hold"), done)
        button.performClick()
        compose.waitForIdle()
        assertEquals(listOf("hold", "tap"), done)
    }

    @Test
    fun aButtonThatCantBeUsedIsNotHeld() {
        show(enabled = false)
        compose.onNodeWithText("Reset").performTouchInput { longClick() }
        compose.waitForIdle()
        assertEquals(emptyList<String>(), done)
    }

    @Test
    fun clearResetAndAddFrameHaveTheirHolds() {
        val ui = "src/main/java/io/github/artcraftandroid/procraft/ui"
        assertTrue(File("$ui/SelectionUi.kt").readText().contains("onHold = { vm.clearSelectionAndLeave() }"))
        assertTrue(File("$ui/TransformUi.kt").readText().contains("onHold = { vm.resetTransformAndLeave() }"))
        assertTrue(File("$ui/AnimationUi.kt").readText().contains("onHold = { vm.duplicateCurrentFrame() }"))
    }
}
