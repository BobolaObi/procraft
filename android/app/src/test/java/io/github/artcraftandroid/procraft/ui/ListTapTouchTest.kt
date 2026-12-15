package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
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

/**
 * Taps on a list of the app's (a lazy column coasting as [ScrollFling] does, the core's rules standing in as
 * [ScrollFlingTest] has them), replayed as a finger makes them, the clock run by hand: tapped while it coasts, a list
 * stops and the tap chooses nothing, and the next tap chooses; tapped once it comes to rest, the first tap chooses; a
 * tap trembling under the touch slop chooses; and the tremble of a tap that stopped the list sets it coasting no more,
 * so the tap after it chooses (#582, #587: run to the coast's own end, every tap for seconds after a flick only stopped
 * the list, and each one's tremble set it coasting again). The screen a pixel a point; rows 44 high.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class ListTapTouchTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private lateinit var list: LazyListState
    private var taps = 0

    private fun show() {
        compose.setContent {
            list = rememberLazyListState()
            val density = LocalDensity.current.density
            LazyColumn(
                Modifier.fillMaxSize().testTag(LIST),
                state = list,
                flingBehavior = ScrollFling(density, 50f * density, ScrollFlingTest.flings, ScrollFlingTest.coastAt),
            ) {
                items(400) { i -> Box(Modifier.fillMaxWidth().height(44.dp).testTag("row$i").clickable { taps++ }) }
            }
        }
        compose.waitForIdle()
        compose.mainClock.autoAdvance = false
    }

    /** Where the list has scrolled to, pixels. */
    private fun at(): Int = compose.runOnIdle { list.firstVisibleItemIndex * 44 + list.firstVisibleItemScrollOffset }

    /** A quick flick up, the finger lifting at speed: the list coasts on. */
    private fun flick() {
        compose.onNodeWithTag(LIST).performTouchInput {
            val start = Offset(centerX, height * 0.85f)
            down(start)
            for (k in 1..6) moveTo(start - Offset(0f, 60f * k), delayMillis = 10)
            up()
        }
    }

    /** A tap at the list's middle: down, a pixel or two of [tremble] (each [periodMs] apart), up. */
    private fun tap(tremble: List<Offset> = emptyList(), periodMs: Long = 30) {
        compose.onNodeWithTag(LIST).performTouchInput {
            val at = center
            down(at)
            var now = at
            for (step in tremble) {
                now += step
                moveTo(now, delayMillis = periodMs)
            }
            advanceEventTime(periodMs)
            up()
        }
    }

    private fun run(ms: Long) {
        compose.mainClock.advanceTimeBy(ms)
    }

    @Test
    fun aTapOnACoastingListStopsItAndTheNextChooses() {
        show()
        flick()
        run(300)
        val coasting = at()
        run(50)
        assertTrue("the list coasts on (${at()} after $coasting)", at() > coasting)
        tap()
        run(100)
        assertEquals("a tap on a coasting list chooses nothing", 0, taps)
        val stopped = at()
        run(500)
        assertEquals("the tap stopped the list", stopped, at())
        tap()
        run(100)
        assertEquals("the next tap chooses", 1, taps)
    }

    @Test
    fun aTapOnceTheListHasComeToRestChooses() {
        show()
        flick()
        // its coast ends where it slows under 20 points a second: within 3.2 s from any flick up to 6000
        run(3200)
        val rest = at()
        run(500)
        assertEquals("at rest", rest, at())
        tap()
        run(100)
        assertEquals("the first tap chooses", 1, taps)
    }

    @Test
    fun aTapTremblingUnderTheSlopChoosesAndScrollsNothing() {
        show()
        val before = at()
        tap(listOf(Offset(2f, 3f), Offset(-1f, -2f), Offset(0f, 2f)))
        run(100)
        assertEquals(1, taps)
        assertEquals("the list stays", before, at())
    }

    @Test
    fun aTapThatStopsAListTremblingSetsItCoastingNoMore() {
        show()
        flick()
        run(300)
        // caught, the finger trembling a pixel as it lifts (well under the least fling, 50 dp a second)
        tap(listOf(Offset(0f, -1f)), periodMs = 40)
        run(20)
        assertEquals(0, taps)
        val stopped = at()
        // tapped again at once
        tap()
        run(100)
        assertEquals("the tap after it chooses", 1, taps)
        assertEquals("the caught list stays caught", stopped, at())
    }

    private companion object {
        const val LIST = "list"
    }
}
