package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.click
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.canvas.CanvasViewModel
import io.github.artcraftandroid.procraft.core.GesturePurpose
import io.github.artcraftandroid.procraft.forgetLanguage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * GitHub #617: the pen set to erase in Gesture controls, the brush in hand. The band under the top bar says so with the
 * page's way beside it: touched, the page opens; a touch on the words is the canvas's; untouched, it goes by itself once
 * there was time to read it. Messages without a way stay as they were.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w800dp-h1280dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class NoticeWayTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private var notice by mutableStateOf<CanvasViewModel.Notice?>(null)
    private var opened: GesturePurpose? = null
    private var canvasTouches = 0

    @Before
    fun shown() {
        forgetLanguage()
        compose.mainClock.autoAdvance = false
        compose.setContent {
            Box(Modifier.fillMaxSize().pointerInput(Unit) { awaitEachGesture { awaitFirstDown().also { canvasTouches++ } } })
            NoticeBand(notice, 48.dp, { if (notice == it) notice = null }) { opened = it; notice = null }
        }
        compose.mainClock.advanceTimeByFrame()
    }

    /** Lets [ms] go by, what changed before told to the interface (the clock standing still, nothing else tells it). */
    private fun after(ms: Long) {
        Snapshot.sendApplyNotifications()
        compose.mainClock.advanceTimeBy(ms)
        compose.waitForIdle()
    }

    private fun tell(n: CanvasViewModel.Notice) {
        compose.runOnUiThread { notice = n }
        after(500)
    }

    @Test
    fun theWayOpensThePageAndTheWordsLeaveTouchesToTheCanvas() {
        tell(CanvasViewModel.Notice("The pen is set to erase", 1, warning = true, page = GesturePurpose.ERASE))
        compose.onNodeWithText("The pen is set to erase").performTouchInput { click() }
        after(100)
        assertEquals("the words' touch is the canvas's", 1, canvasTouches)
        assertNull(opened)
        // long enough to read: there past where a warning would have gone
        after(2_500)
        compose.onNodeWithText("Gesture controls").performTouchInput { click() }
        after(100)
        assertEquals(GesturePurpose.ERASE, opened)
        assertEquals(1, canvasTouches)
        compose.onNodeWithText("The pen is set to erase").assertDoesNotExist()
    }

    @Test
    fun leftAloneItGoesByItselfAndOtherMessagesHaveNoWay() {
        tell(CanvasViewModel.Notice("The pen is set to erase", 1, warning = true, page = GesturePurpose.ERASE))
        after(6_000)
        compose.onNodeWithText("The pen is set to erase").assertDoesNotExist()
        assertNull(notice)
        tell(CanvasViewModel.Notice("Undo Lasso fill", 2))
        compose.onNodeWithText("Undo Lasso fill").assertExists()
        compose.onNodeWithText("Gesture controls").assertDoesNotExist()
        after(1_500)
        compose.onNodeWithText("Undo Lasso fill").assertDoesNotExist()
    }
}
