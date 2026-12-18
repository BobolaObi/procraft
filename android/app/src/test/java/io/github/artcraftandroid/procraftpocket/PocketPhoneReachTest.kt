package io.github.artcraftandroid.procraftpocket

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.ui.ActivityKnown
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * GitHub #609, the phone interface's side of it: what ran past a phone's foot unscrolled. Delays & Timers' one-height
 * sheet on a short phone (Selection mask visibility cut off); Selection's Save & Load past three kept selections (the
 * fourth a sliver, the rest none); a menu opened from a low row with the phone's buttons at its foot (the app drawn to
 * the edges: its last rows under them). Each is put in a phone's window and its last row reached.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class PocketPhoneReachTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private fun screenBottom(): Float = compose.onRoot().fetchSemanticsNode().size.height.toFloat()

    /** Where the node ends down the window, unclipped. */
    private fun SemanticsNodeInteraction.bottom(): Float = fetchSemanticsNode().let { it.positionInRoot.y + it.size.height }

    private fun Dp.px(): Float = with(compose.density) { toPx() }

    /** Swipes up [times] at [x] from [from] to [to] (pixels down the window). */
    private fun swipeUp(x: Float, from: Float, to: Float, times: Int = 6) = repeat(times) {
        compose.onRoot().performTouchInput { swipe(Offset(x, from), Offset(x, to), 300) }
        compose.waitForIdle()
    }

    @Test
    @Config(qualifiers = "w360dp-h600dp")
    fun theDelaysScrollToTheMasksSliderInTheirShortSheet() {
        compose.setContent {
            PocketTheme(light = true) {
                PocketSheet(Detent.Half, {}, {}, detents = listOf(Detent.Half)) { DelayRows(PocketDelays()) { _, _ -> } }
            }
        }
        val last = compose.onNodeWithText(DelayRow.MaskVisibility.label)
        val screen = screenBottom()
        // its name, then 12 and the 24-tall track under it
        val track = 36.dp.px()
        assertTrue("the delays (to ${last.bottom() + track} px) outrun the sheet (to $screen px)", last.bottom() + track > screen)
        // up from the sheet's foot, over the names (a slider takes only sideways drags)
        swipeUp(180.dp.px(), screen - 10.dp.px(), screen - 250.dp.px())
        assertTrue("its track ends at ${last.bottom() + track} px, the screen at $screen", last.bottom() + track <= screen + 0.5f)
    }

    @Test
    @Config(qualifiers = "w390dp-h844dp")
    fun saveAndLoadScrollsToItsLastKeptSelection() {
        val page = SelectionPageSize.Tall - TransformPageSize.Grabber
        compose.setContent {
            PocketTheme(light = true) {
                Box(Modifier.fillMaxWidth().height(page).testTag("page")) {
                    SavedSelectionsPage(List(6) { null }, canSave = true, onSave = {}, onLoad = {}, onBack = {})
                }
            }
        }
        val last = compose.onNodeWithText("Selection 6")
        val foot = compose.onNodeWithTag("page").bottom()
        assertTrue("six kept (to ${last.bottom()} px) outrun the page (to $foot px)", last.bottom() > foot)
        swipeUp(195.dp.px(), foot - 10.dp.px(), (SelectionPageSize.GroupTop - TransformPageSize.Grabber + 10.dp).px())
        assertTrue("Selection 6 ends at ${last.bottom()} px, the page at $foot", last.bottom() <= foot + 0.5f)
    }

    @Test
    @Config(qualifiers = "w360dp-h640dp")
    fun aLayersOptionsFromALowRowStandAboveThePhonesButtons() {
        val names = layerOptionNames(text = false, filter = false)
        val buttons = 48.dp
        compose.setContent {
            BoxWithConstraints(Modifier.fillMaxSize()) {
                // the current layer's row low in the list, as placed by the whole screen
                val (x, y) = plainMenuOrigin(16.dp, maxHeight - 80.dp, names.size, maxHeight, 0.dp)
                MenuLayer(MenuShown(listOf(names.map { MenuItem(it) {} }), x, y, plain = true), foot = buttons) {}
            }
        }
        val last = compose.onNodeWithText(names.last())
        val room = screenBottom() - buttons.px() - MenuSize.BottomMargin.px()
        swipeUp((16.dp + MenuSize.PlainWidth / 2).px(), room - 10.dp.px(), 40.dp.px())
        assertTrue("${names.last()} ends at ${last.bottom()} px, the buttons' top less the margin at $room", last.bottom() <= room + 0.5f)
        assertTrue("and stands whole", last.fetchSemanticsNode().size.height >= MenuSize.PlainRow.px() - 0.5f)
    }
}
