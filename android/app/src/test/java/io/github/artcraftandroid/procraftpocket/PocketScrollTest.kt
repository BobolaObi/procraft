package io.github.artcraftandroid.procraftpocket

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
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
 * Discord (the pen settings wouldn't scroll at all on a phone, the tablet interface's would): the
 * brush studio's pane was laid out as tall as the screen from under the drawing pad, so it ran 379
 * past the screen's foot. A page that fitted that scrolled not at all, its last rows off the
 * screen; a longer one never brought its last 379 into view. The pages' icons did the same on a
 * short phone, and a long menu (a layer's options) on a turned one ran off the foot unscrolled.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class PocketScrollTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private fun screenBottom(): Float = compose.onRoot().fetchSemanticsNode().size.height.toFloat()

    /** Where the node ends down the screen, unclipped (bounds in the root are cut to what scrolls them). */
    private fun SemanticsNodeInteraction.bottom(): Float = fetchSemanticsNode().let { it.positionInRoot.y + it.size.height }

    /** Swipes up [times] at [x] (dp across the screen), from near the foot to [to] (dp down it). */
    private fun swipeUp(x: Dp, to: Dp, times: Int = 6) = repeat(times) {
        compose.onRoot().performTouchInput { swipe(Offset(x.toPx(), height - 20f), Offset(x.toPx(), to.toPx()), 200) }
        compose.waitForIdle()
    }

    @Test
    @Config(qualifiers = "w390dp-h844dp")
    fun everyStudioPageScrollsToItsLastRow() {
        var shown by mutableIntStateOf(0)
        compose.setContent {
            BoxWithConstraints(Modifier.fillMaxSize()) {
                val page = POCKET_STUDIO[shown]
                val last = page.sections.last().rows.last()
                StudioPagePane(page, maxWidth, maxHeight) { row -> PageRow(row, if (row === last) "last" else null) }
            }
        }
        var past = 0
        for (i in POCKET_STUDIO.indices) {
            shown = i
            compose.waitForIdle()
            val screen = screenBottom()
            if (compose.onNodeWithTag("last").bottom() > screen) past++
            swipeUp(195.dp, PocketSize.StudioPaneTop + 20.dp)
            val bottom = compose.onNodeWithTag("last").bottom()
            assertTrue("${POCKET_STUDIO[i].name}: its last row ends at $bottom px, the screen at $screen", bottom <= screen + 0.5f)
        }
        // the pages that run past the foot unscrolled, which the swipes had to bring up
        assertTrue("no page longer than the room", past > 0)
    }

    @Test
    @Config(qualifiers = "w360dp-h640dp")
    fun thePagesIconsScrollToTheLastOnAShortPhone() {
        compose.setContent {
            BoxWithConstraints(Modifier.fillMaxSize()) { StudioRail(0, maxHeight, 0.dp) {} }
        }
        val last = compose.onNodeWithContentDescription(POCKET_STUDIO.last().name)
        val screen = screenBottom()
        assertTrue("the icons run past a short phone's foot", last.bottom() > screen)
        swipeUp(PocketSize.StudioRailX + PocketSize.StudioRailCell / 2, PocketSize.StudioRailTop + 20.dp)
        assertTrue("About's icon ends at ${last.bottom()} px, the screen at $screen", last.bottom() <= screen + 0.5f)
    }

    @Test
    @Config(qualifiers = "w844dp-h390dp-land")
    fun aLayersOptionsScrollToTheLastOnATurnedPhone() {
        val names = layerOptionNames(text = false, filter = false)
        compose.setContent {
            BoxWithConstraints(Modifier.fillMaxSize()) {
                val (x, y) = plainMenuOrigin(16.dp, maxHeight / 2, names.size, maxHeight, 0.dp)
                MenuLayer(MenuShown(listOf(names.map { MenuItem(it) {} }), x, y, plain = true)) {}
            }
        }
        val last = compose.onNodeWithText(names.last())
        val screen = screenBottom()
        val (tall, row) = with(compose.density) { plainMenuHeight(names.size).toPx() to MenuSize.PlainRow.toPx() }
        assertTrue("the options ($tall px) outrun a turned phone ($screen px)", tall > screen)
        swipeUp(16.dp + MenuSize.PlainWidth / 2, 20.dp)
        // whole (unscrolled, the rows past the foot were squeezed to nothing) and on the screen
        val shown = last.fetchSemanticsNode().size.height
        assertTrue("${names.last()} stands $shown px tall, a row $row", shown >= row - 0.5f)
        assertTrue("${names.last()} ends at ${last.bottom()} px, the screen at $screen", last.bottom() <= screen + 0.5f)
    }

    /** A page's row: a slider as the studio draws it, any other row a box of its height (estimated where it needs the brush). */
    @Composable
    private fun PageRow(row: StudioRow, tag: String?) {
        Box(if (tag != null) Modifier.testTag(tag) else Modifier) {
            if (row is StudioRow.Slider) {
                StudioSlider(row.label, 0.5f, "50%", false) {}
            } else {
                Box(Modifier.width(260.dp).height(rowHeight(row)))
            }
        }
    }

    private fun rowHeight(row: StudioRow): Dp = when (row) {
        is StudioRow.Kinds -> StudioKindsSize.Height
        is StudioRow.Toggle -> StudioPageSize.ToggleRow
        is StudioRow.Choice -> StudioPageSize.ChoiceRow * row.options.size
        StudioRow.About -> 320.dp
        else -> 64.dp
    }
}
