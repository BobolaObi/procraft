package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * Two rows pinched together merge their layers for good, so only a pinch meant as one counts ([PinchRule]): the
 * fingers start at least half a row apart and close by 0.65 of that and by at least 16 dp; the palm's or the
 * sleeve's two contacts a few pixels apart, a finger's jitter, a touch the system cancels, merge nothing. The screen a pixel a
 * point; the rows 69 high; a finger of the pinch at a row's middle is 34.5 into it.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class PinchRowsTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private val merged = mutableListOf<Pair<ULong, ULong>>()

    private fun list() {
        merged.clear()
        compose.setContent {
            val row = with(LocalDensity.current) { 69.dp.toPx() }
            Box(
                Modifier.width(200.dp).height(69.dp * 4).testTag("list")
                    .pinchRows({ Offset.Zero }, { y -> if (y < 0f || y >= row * 4) null else (y / row).toInt().toULong() }, {}) { a, b ->
                        merged += a to b
                    },
            )
        }
    }

    /** Two fingers down at [y0] and [y1] (px, in the list), moved to [z0] and [z1], then [end]ed. */
    private fun pinch(y0: Float, y1: Float, z0: Float, z1: Float, end: (TouchInjectionScope) -> Unit = { it.up(1); it.up(0) }) {
        compose.onNodeWithTag("list").performTouchInput {
            down(0, Offset(50f, y0))
            down(1, Offset(120f, y1))
            // in steps, as fingers move
            for (i in 1..4) {
                moveTo(0, Offset(50f, y0 + (z0 - y0) * i / 4))
                moveTo(1, Offset(120f, y1 + (z1 - y1) * i / 4))
            }
            end(this)
        }
        compose.waitForIdle()
    }

    @Test
    fun a_pinch_from_one_row_s_middle_to_the_next_closed_by_a_third_merges() {
        list()
        pinch(34.5f, 103.5f, 52f, 86f)
        assertEquals(listOf(0uL to 1uL), merged)
    }

    @Test
    fun two_contacts_a_few_pixels_apart_across_a_row_edge_merge_nothing() {
        list()
        // a palm's: 4 px apart over the edge of rows 0 and 1, rolling a pixel or two
        pinch(67f, 71f, 68f, 70f)
        assertTrue(merged.isEmpty())
        // even closing right up to each other
        pinch(67f, 71f, 69f, 69.5f)
        assertTrue(merged.isEmpty())
    }

    @Test
    fun a_pinch_starting_less_than_half_a_row_apart_merges_nothing_however_far_it_closes() {
        list()
        pinch(59f, 79f, 69f, 70f)
        assertTrue(merged.isEmpty())
    }

    @Test
    fun jitter_on_a_wide_start_merges_nothing() {
        list()
        pinch(34.5f, 103.5f, 36f, 102f)
        assertTrue(merged.isEmpty())
        // nor a sixth closed: the fingers only shift
        pinch(34.5f, 103.5f, 40f, 98f)
        assertTrue(merged.isEmpty())
    }

    @Test
    fun a_start_near_the_least_closing_less_than_16_dp_merges_nothing_and_more_does() {
        list()
        // 40 apart: 0.65 is 26 (14 closed), but the least is 16
        pinch(50f, 90f, 55f, 80f)
        assertTrue(merged.isEmpty())
        pinch(50f, 90f, 57f, 74f)
        assertEquals(listOf(0uL to 1uL), merged)
    }

    @Test
    fun a_touch_the_system_cancels_merges_nothing_even_closed_enough() {
        list()
        pinch(34.5f, 103.5f, 52f, 86f) { it.cancel() }
        assertTrue(merged.isEmpty())
        // and the next one counts as it should
        pinch(34.5f, 103.5f, 52f, 86f)
        assertEquals(1, merged.size)
    }

    @Test
    fun the_rule_by_its_numbers() {
        val d = 2.625f
        val row = 69f * d
        // a row's middles, closed to 0.60
        assertTrue(PinchRule.counts(0f, row, 0.2f * row, 0.8f * row, d))
        // closed to 0.64, and short of it at 0.68
        assertTrue(PinchRule.counts(0f, row, 0.18f * row, 0.82f * row, d))
        assertFalse(PinchRule.counts(0f, row, 0.16f * row, 0.84f * row, d))
        // 4 px apart, closed to nothing
        assertFalse(PinchRule.counts(0f, 4f, 2f, 2f, d))
        // the least start: half a row (34.5 dp) in, a hair less out
        assertTrue(PinchRule.mayStart(0f, 34.5f * d, d))
        assertFalse(PinchRule.mayStart(0f, 34.4f * d, d))
        // the least closing: 40 dp apart closed by 15 dp (past the share, 25 left of 26) is short of 16
        assertFalse(PinchRule.counts(0f, 40f * d, 0f, 25f * d, d))
        assertTrue(PinchRule.counts(0f, 40f * d, 0f, 24f * d, d))
        // fingers that crossed count by how far apart they are
        assertTrue(PinchRule.counts(0f, row, 0.6f * row, 0.4f * row, d))
    }
}
