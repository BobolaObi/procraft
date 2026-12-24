package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.InterfacePart
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The interface over a canvas rests while nothing changes: a frosted bar isn't composed again for being where it was. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w1280dp-h800dp-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class FrostRestsTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private fun frames(n: Int) = repeat(n) { compose.mainClock.advanceTimeByFrame() }

    @Test
    fun aFrostedBarIsComposedAgainOnlyAsItMoves() {
        var composed = 0
        var down by mutableStateOf(0.dp)
        var told = emptyList<Float>()
        compose.mainClock.autoAdvance = false
        compose.setContent {
            CompositionLocalProvider(LocalBackdrops provides Backdrops { panels, _ -> told = panels }) {
                PartScaled(InterfacePart.TOP_BAR, drawn = true) {
                    composed++
                    Box(Modifier.offset(y = down).drawnAtHeldPart(InterfacePart.TOP_BAR).then(rememberFrost(0.dp)).fillMaxWidth().height(44.dp))
                }
            }
        }
        frames(10)
        val was = composed
        frames(30)
        assertEquals("composed again while nothing changes", was, composed)
        val top = told[1]
        compose.runOnUiThread {
            down = 20.dp
            Snapshot.sendApplyNotifications()
        }
        frames(5)
        assertEquals("the glass goes where the bar went", top + 20f, told[1])
        val moved = composed
        assertTrue(moved > was)
        frames(30)
        assertEquals(moved, composed)
    }
}
