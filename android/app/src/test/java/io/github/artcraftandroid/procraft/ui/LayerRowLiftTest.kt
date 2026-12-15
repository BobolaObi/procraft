package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.getBoundsInRoot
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
 * Discord (0.0.9): a layer's row held to move it showed nothing until the pen moved. Wired as the
 * Layers panel wires its rows ([rememberRowLift], [liftedRow] under a hold that picks it up), a row
 * 300 by 69 held still: before the hold picks it up it is as it was; picked up, still unmoved, it
 * lifts to [Motion.ARTWORK_LIFTED] times its size within [Motion.artworkLift]; let go, it settles
 * back.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class LayerRowLiftTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private var held by mutableStateOf(false)
    private var moved = false

    /** The row's scale as last composed (read each frame of its animation). */
    private var liftNow = 0f

    private fun width() = compose.onNodeWithTag("inside").getBoundsInRoot().let { it.right - it.left }.value

    @Test
    fun aRowHeldStillLiftsOnceItIsPickedUpAndSettlesWhenLetGo() {
        compose.mainClock.autoAdvance = false
        compose.setContent {
            Box(Modifier.fillMaxSize()) {
                val lift = rememberRowLift(held)
                liftNow = lift.value
                Box(
                    Modifier.offset(20.dp, 100.dp).size(300.dp, 69.dp)
                        .liftedRow({ lift.value }, RoundedCornerShape(8.dp))
                        .testTag("row")
                        .pointerInput(Unit) {
                            detectDragGesturesAfterLongPress(
                                onDragStart = { held = true },
                                onDrag = { change, _ -> moved = true; change.consume() },
                                onDragEnd = { held = false },
                                onDragCancel = { held = false },
                            )
                        },
                ) {
                    Box(Modifier.fillMaxSize().testTag("inside"))
                }
            }
        }
        compose.mainClock.advanceTimeBy(100)
        assertEquals(300f, width(), 0.01f)
        assertEquals(1f, liftNow, 1e-6f)
        compose.onNodeWithTag("row").performTouchInput { down(center) }
        // held, not yet picked up (a long press's time is 400 ms): as it was
        compose.mainClock.advanceTimeBy(250)
        assertEquals(false, held)
        assertEquals(300f, width(), 0.01f)
        assertEquals(1f, liftNow, 1e-6f)
        // picked up, still unmoved: lifting, then lifted
        compose.mainClock.advanceTimeBy(300)
        assertTrue("picked up", held)
        compose.mainClock.advanceTimeBy(400)
        assertEquals(false, moved)
        assertEquals(Motion.ARTWORK_LIFTED, liftNow, 1e-4f)
        assertEquals(300f * Motion.ARTWORK_LIFTED, width(), 0.5f)
        assertEquals(1f, rowLifted(Motion.ARTWORK_LIFTED), 1e-6f)
        // let go: it settles back (its scale as composed; the layer's bounds follow at the next draw)
        compose.onNodeWithTag("row").performTouchInput { up() }
        compose.mainClock.advanceTimeBy(400)
        assertEquals(false, held)
        assertEquals(1f, liftNow, 1e-4f)
        assertEquals(0f, rowLifted(1f), 1e-6f)
    }
}
