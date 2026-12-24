package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.clickable
import io.github.artcraftandroid.procraft.core.InterfacePart
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** What a plugin's switch moves or sizes goes there smoothly, and is then exactly there; the canvas under it is there at once. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w1280dp-h800dp-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class InterfaceGlideTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private val evenly = List(InterfacePart.entries.size) { 1f }
    private var place by mutableStateOf(InterfacePlace(Clearance(), 1f, evenly))
    private var taps = 0
    private val at = mutableMapOf<String, Rect>()
    private lateinit var glide: InterfaceGlide

    private fun Modifier.told(name: String) = testTag(name).onGloballyPositioned { at[name] = it.boundsInWindow(clipBounds = false) }

    private fun show() {
        compose.mainClock.autoAdvance = false
        compose.setContent {
            glide = rememberInterfaceGlide(place, shows = true)
            ProCraftTheme(place.size, place.clear) {
                Box(Modifier.fillMaxSize()) {
                    Box(Modifier.fillMaxSize().told("canvas"))
                    OnItsWay(glide) {
                        Box(Modifier.fillMaxSize().shownOnItsWay(glide).drawnAtHeldSize()) {
                            Box(Modifier.fillMaxWidth().height(44.dp).told("bar").clickable { taps++ })
                            Box(Modifier.align(Alignment.BottomEnd).size(100.dp, 40.dp).told("corner"))
                        }
                    }
                }
            }
        }
        frames(3)
    }

    private fun frames(n: Int) = repeat(n) { compose.mainClock.advanceTimeByFrame() }

    /** The plugin's switch has it go to [to]: seen by the next frame, as the app's own changes are. */
    private fun go(to: InterfacePlace) = compose.runOnUiThread {
        place = to
        Snapshot.sendApplyNotifications()
    }

    private fun top() = at.getValue("bar").top

    @After
    fun put() {
        Pc.heldSize = null
        Pc.glidingSize = null
        Pc.glidingParts = null
        Pc.sizeLetGo = null
        Pc.sizesAtOnce = false
    }

    @Test
    fun keptClearOfTheStatusBarTheInterfaceSlidesDownFromItAndBack() {
        show()
        assertEquals(0f, top())
        go(place.copy(clear = Clearance(top = 48)))
        val seen = mutableListOf<Float>()
        repeat(12) {
            frames(1)
            seen += top()
            // the canvas is where it stays from the first frame on, sized once
            assertEquals(Rect(0f, 48f, 1280f, 800f), at.getValue("canvas"))
            // what is at the bottom never moved
            assertEquals(800f, at.getValue("corner").bottom)
        }
        assertTrue("$seen", seen.zipWithNext().all { (a, b) -> b >= a } && seen.count { it > 4f && it < 44f } >= 5)
        // half way: between its two places, and what the interface keeps clear of told as it is
        assertTrue("$seen", glide.moves && glide.clear.top in 1..47)
        frames(20)
        assertEquals(Rect(0f, 48f, 1280f, 92f), at.getValue("bar"))
        assertTrue(!glide.moves)
        go(place.copy(clear = Clearance()))
        frames(9)
        assertTrue("${top()}", top() > 2f && top() < 46f)
        frames(30)
        assertEquals(Rect(0f, 0f, 1280f, 44f), at.getValue("bar"))
        assertEquals(Rect(1180f, 760f, 1280f, 800f), at.getValue("corner"))
    }

    @Test
    fun switchedBackOnItsWayItGoesOnFromWhereItIs() {
        show()
        go(place.copy(clear = Clearance(top = 48)))
        frames(10)
        val there = top()
        assertTrue("$there", there > 4f && there < 44f)
        go(place.copy(clear = Clearance()))
        frames(1)
        // no further than a frame's travel at its fastest (48 px over 300 ms, eased: under 5) from where it was
        assertEquals(there, top(), 5f)
        val turned = top()
        frames(4)
        assertTrue("$turned then ${top()}", top() < turned && top() > 0f)
        frames(30)
        assertEquals(0f, top())
    }

    @Test
    fun aSizeAPluginSwitchesGrowsToItAndIsLaidOutOnce() {
        show()
        go(place.copy(size = 1.25f))
        val tall = mutableListOf<Float>()
        repeat(12) {
            frames(1)
            tall += at.getValue("bar").height
        }
        assertTrue("$tall", tall.zipWithNext().all { (a, b) -> b >= a - 0.5f } && tall.count { it > 45f && it < 54f } >= 4)
        frames(20)
        assertEquals(55f, at.getValue("bar").height)
        assertNull(Pc.glidingSize)
        assertNull(Pc.sizeLetGo)
        assertEquals(1280f, at.getValue("corner").right)
    }

    @Test
    fun aPartsSizeGoesThereToo() {
        show()
        val bar = InterfacePart.TOP_BAR
        val bigger = evenly.mapIndexed { i, s -> if (i == bar.ordinal) 1.2f else s }
        Pc.partScales = bigger
        go(place.copy(parts = bigger))
        frames(9)
        assertTrue("${Pc.partScale(bar)}", Pc.partScale(bar) > 1.02f && Pc.partScale(bar) < 1.18f)
        assertEquals(1.2f, Pc.partLaidOut(bar))
        frames(30)
        assertEquals(1.2f, Pc.partScale(bar))
        Pc.partScales = evenly
    }

    @Test
    fun whatASliderSetIsThereAtOnce() {
        show()
        Pc.sizesAtOnce = true
        go(place.copy(size = 1.25f))
        frames(2)
        assertEquals(55f, at.getValue("bar").height)
        assertTrue(!glide.moves)
        // the switch after it goes smoothly again
        go(place.copy(size = 1f))
        frames(9)
        assertTrue(glide.moves)
        frames(30)
        assertEquals(44f, at.getValue("bar").height)
    }

    @Test
    fun onItsWayItIsTouchedWhereItShows() {
        show()
        go(place.copy(clear = Clearance(top = 48)))
        frames(8)
        compose.onNodeWithTag("bar").performTouchInput { click() }
        frames(30)
        assertEquals(1, taps)
    }

    @Test
    fun theSystemsBarsChangingMoveItAtOnce() {
        place = (place.copy(clear = Clearance(top = 48)))
        show()
        go(place.copy(clear = Clearance(top = 60)))
        frames(2)
        assertEquals(60f, top())
    }
}
