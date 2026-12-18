package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.ScrollState
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipe
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.forgetLanguage
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * GitHub #609 (a phone, the tablet interface, the phone on its side): a layer's options showed nothing past Mask and
 * the drawing pad's settings ran past the screen's foot, neither scrolling; the colour disc's list scrolled, but only
 * from a few points beside the disc, which took every touch on its square. Each is put in a phone's window here and
 * its last row reached by swiping up on it; the disc's square leaves a drag from its corners to the list. Upright, the
 * menus stand whole and still do.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class PhoneMenusReachTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @Before
    fun english() = forgetLanguage()

    private fun screenBottom(): Float = compose.onRoot().fetchSemanticsNode().size.height.toFloat()

    /** Where the node ends down the window, unclipped (as laid out, scrolled or not). */
    private fun SemanticsNodeInteraction.bottom(): Float = fetchSemanticsNode().let { it.positionInRoot.y + it.size.height }

    private fun SemanticsNodeInteraction.height(): Float = fetchSemanticsNode().size.height.toFloat()

    /** Swipes up [times] at [x] from [from] to [to] (dp down the window). */
    private fun swipeUp(x: Dp, from: Dp, to: Dp, times: Int = 6) = repeat(times) {
        compose.onRoot().performTouchInput { swipe(Offset(x.toPx(), from.toPx()), Offset(x.toPx(), to.toPx()), 300) }
        compose.waitForIdle()
    }

    /** A plain layer's thirteen options, as the core gives them, the last Combine Down. */
    private val plainLayer = listOf(
        "Rename", "Select", "Copy", "Fill Layer", "Clear", "Alpha Lock", "Mask", "Clipping Mask", "Drawing Assist", "Invert", "Reference",
        "Merge Down", "Combine Down",
    ).map { OptionLine(it, checked = if (it == "Alpha Lock") false else null) {} }

    /**
     * The options' card where its popup puts options too tall to centre on their row: as high as they go (their top at
     * [OptionsTop], the shadow's room above it), in the whole window as a popup is laid out.
     */
    private fun showOptions() {
        compose.setContent {
            val (top, room) = with(compose.density) { 57.dp.roundToPx() to OptionsShadowRoom.roundToPx() }
            Box(Modifier.fillMaxSize()) {
                Box(Modifier.offset { IntOffset(0, top - room) }) {
                    LayerOptionsCard(Modifier, plainLayer, top, {}, Modifier.verticalScroll(rememberScrollState()))
                }
            }
        }
    }

    /** The options reach their last row: on the window, the card's shadow's room under it, and whole. */
    private fun optionsReachTheirLastRow() {
        val last = compose.onNodeWithText("Combine Down")
        val screen = screenBottom()
        val (room, row) = with(compose.density) { OptionsShadowRoom.toPx() to 38.dp.toPx() }
        swipeUp(OptionsShadowRoom + 97.dp, with(compose.density) { (screen - room).toDp() } - 30.dp, 80.dp)
        assertEquals("Combine Down stands a whole row", row, last.height(), 0.5f)
        assertTrue("Combine Down ends at ${last.bottom()} px, the card at most at ${screen - room}", last.bottom() <= screen - room + 0.5f)
        // and the first comes back
        repeat(6) {
            compose.onRoot().performTouchInput { swipe(Offset((OptionsShadowRoom + 97.dp).toPx(), 80.dp.toPx()), Offset((OptionsShadowRoom + 97.dp).toPx(), (screen - room) - 30.dp.toPx()), 300) }
            compose.waitForIdle()
        }
        val first = compose.onNodeWithText("Rename")
        assertTrue("Rename back at ${first.fetchSemanticsNode().positionInRoot.y} px, under the top", first.fetchSemanticsNode().positionInRoot.y >= with(compose.density) { 57.dp.toPx() } - 0.5f)
    }

    @Test
    @Config(qualifiers = "w891dp-h411dp-land")
    fun aLayersOptionsScrollToCombineDownOnAPhoneOnItsSide() {
        showOptions()
        val screen = screenBottom()
        val tall = with(compose.density) { (57.dp + 7.dp * 2 + 38.dp * plainLayer.size).toPx() }
        assertTrue("the options ($tall px from the top) outrun the phone ($screen px)", tall > screen)
        optionsReachTheirLastRow()
    }

    @Test
    @Config(qualifiers = "w800dp-h360dp-land")
    fun aLayersOptionsScrollToCombineDownOnASmallPhoneOnItsSide() {
        showOptions()
        optionsReachTheirLastRow()
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun uprightTheOptionsStandWhole() {
        showOptions()
        val last = compose.onNodeWithText("Combine Down")
        val first = compose.onNodeWithText("Rename")
        val card = last.bottom() - first.fetchSemanticsNode().positionInRoot.y
        assertEquals("all thirteen rows, unscrolled", with(compose.density) { 38.dp.toPx() } * plainLayer.size, card, 1f)
        assertTrue(last.bottom() <= screenBottom())
    }

    @Test
    fun theOptionsRoomRunsFromTheirTopToTheShadowAboveTheFoot() {
        assertEquals(1080 - 150 - 137, optionsMost(1080, 150, 137, 168))
        // never less than an empty card's pill
        assertEquals(168, optionsMost(300, 150, 137, 168))
    }

    private val pad = PadSettings(0.5f, 0, false, {}, {}, {}, {}, {})

    private fun showPad() {
        compose.setContent {
            BoxWithConstraints(Modifier.fillMaxSize()) {
                PadMenuCard(pad, 14.dp, padMenuRoom(maxHeight), Modifier.verticalScroll(rememberScrollState()))
            }
        }
    }

    /** The pad's settings reach Reset all brush settings, 14 above the foot, whole. */
    private fun padReachesReset() {
        val last = compose.onNodeWithText("Reset all brush settings")
        val screen = screenBottom()
        val foot = with(compose.density) { PadMenuFoot.toPx() }
        // from low on the card (not its size slider, which takes a drag as its own)
        swipeUp(14.dp + 160.dp, with(compose.density) { (screen - foot).toDp() } - 20.dp, PadMenuTop + 20.dp)
        assertTrue("Reset ends at ${last.bottom()} px, the screen's room at ${screen - foot}", last.bottom() <= screen - foot + 0.5f)
        assertTrue("Reset shows (${last.bottom() - last.height()} px down)", last.bottom() - last.height() >= with(compose.density) { PadMenuTop.toPx() })
    }

    @Test
    @Config(qualifiers = "w891dp-h411dp-land")
    fun theDrawingPadsSettingsScrollToResetOnAPhoneOnItsSide() {
        showPad()
        val last = compose.onNodeWithText("Reset all brush settings")
        assertTrue("the settings (to ${last.bottom()} px) outrun the phone (${screenBottom()} px)", last.bottom() > screenBottom())
        padReachesReset()
    }

    @Test
    @Config(qualifiers = "w800dp-h360dp-land")
    fun theDrawingPadsSettingsScrollToResetOnASmallPhoneOnItsSide() {
        showPad()
        padReachesReset()
    }

    @Test
    @Config(qualifiers = "w411dp-h891dp")
    fun uprightThePadsSettingsStandWhole() {
        showPad()
        val last = compose.onNodeWithText("Reset all brush settings")
        assertTrue(last.bottom() <= screenBottom() - with(compose.density) { PadMenuFoot.toPx() })
    }

    @Test
    fun thePadsRoomRunsToItsFootAsFromItsSides() {
        assertEquals(411f - 79f - 14f, padMenuRoom(411.dp).value, 0.01f)
        assertEquals(41f, padMenuRoom(100.dp).value, 0.01f)
    }

    /**
     * The disc's square ([awaitPickerDown] with the ring's reach, as the disc and the colour models' discs take their
     * touches) in a list that scrolls: a drag from its top left corner, outside the ring, scrolls the list and picks
     * nothing; one on the ring is the ring's, the list staying.
     */
    @Test
    @Config(qualifiers = "w891dp-h411dp-land")
    fun aDragFromTheDiscsCornersScrollsTheList() {
        var picked = 0
        lateinit var scroll: ScrollState
        compose.setContent {
            scroll = rememberScrollState()
            Column(Modifier.fillMaxSize().verticalScroll(scroll)) {
                Box(
                    Modifier.offset(x = 6.dp).size(364.dp).testTag("disc").pointerInput(Unit) {
                        awaitEachGesture {
                            val down = awaitPickerDown(pickerReach(182.dp.toPx(), 105.dp.toPx(), 1f)) ?: return@awaitEachGesture
                            picked++
                            while (true) {
                                val ch = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                                if (!ch.pressed) break
                                ch.consume()
                            }
                        }
                    },
                )
                Box(Modifier.fillMaxWidth().height(600.dp).testTag("rest"))
            }
        }
        // on the ring (its middle, 153 right of the square's middle): the ring's, the list staying
        compose.onNodeWithTag("disc").performTouchInput { swipe(Offset(centerX + 153.dp.toPx(), centerY), Offset(centerX + 153.dp.toPx(), centerY - 100.dp.toPx()), 300) }
        compose.waitForIdle()
        assertEquals("the ring took that one", 1, picked)
        assertEquals("the list stayed", 0, scroll.value)
        // from the bottom right corner (14 in: 238 from the middle, the ring's edge 182 out), up: the list scrolls
        compose.onNodeWithTag("disc").performTouchInput { swipe(Offset(width - 14.dp.toPx(), height - 14.dp.toPx()), Offset(width - 14.dp.toPx(), 20.dp.toPx()), 300) }
        compose.waitForIdle()
        assertEquals("a drag from the corner picked nothing", 1, picked)
        assertTrue("the list scrolled (${scroll.value} px)", scroll.value > 0)
    }

    @Test
    fun aDiscReachesTheRingsEdgeOrTheGrownDisc() {
        assertEquals(182f, pickerReach(182f, 105f, 1f), 0f)
        // pinched past its own size, the ring shrinks with it
        assertEquals(91f, pickerReach(182f, 52.5f, 0.5f), 0f)
        // grown over the ring and past it, as far as the disc reaches
        assertEquals(105f * 2.5f, pickerReach(182f, 105f * 2.5f, 2.5f), 0f)
    }

    /** Both disc pickers take their touches through [awaitPickerDown], as far as [pickerReach] says. */
    @Test
    fun bothDiscsLeaveTheirCornersToTheList() {
        val panel = File("src/main/java/io/github/artcraftandroid/procraft/ui/ColorPanel.kt").readText()
        assertEquals(2, Regex("""awaitPickerDown\(pickerReach\(ringOuter\.toPx\(\), discEdge, zoom\.value\)\) \?: return@awaitEachGesture""").findAll(panel).count())
    }
}
