package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import io.github.artcraftandroid.procraft.core.TextHandle
import io.github.artcraftandroid.procraft.core.TextSide
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * Discord (a Galaxy phone in the full interface: a finger right on a handle of the letters chosen moved the whole text):
 * the touches on a text being edited ([textTouches], both interfaces'), by a finger. The text here: its box, a handle
 * at two of its places and a dot at its left side, taken as the core takes them. The screen 2 pixels a dp.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "xhdpi")
class TextHandleTouchTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private val box = Rect(100f, 200f, 500f, 300f)
    private val start = Offset(250f, 200f)
    private val end = Offset(330f, 300f)
    private val left = Offset(100f, 250f)

    /** What the touches did, each once however many moves it took. */
    private val did = mutableListOf<String>()
    private var draggedTo = Offset.Zero

    private val text = object : TouchedText {
        fun did(what: String) {
            if (did.lastOrNull() != what) did += what
        }

        override fun handleAt(at: Offset, reach: Float, sideReach: Float): TextHandle? =
            listOf(TextHandle.START to start, TextHandle.END to end).map { (h, p) -> h to (p - at).getDistance() }
                .filter { it.second <= reach }.minByOrNull { it.second }?.first

        override fun beginHandle(handle: TextHandle, from: Offset): Boolean {
            did("handle $handle from ${from.x.toInt()},${from.y.toInt()}")
            return true
        }

        override fun dragHandle(to: Offset) {
            did("dragged")
            draggedTo = to
        }

        override fun sideAt(at: Offset, reach: Float) = TextSide.LEFT.takeIf { (left - at).getDistance() <= reach }
        override fun beginSide(side: TextSide, from: Offset): Boolean {
            did("side $side")
            return true
        }

        override fun dragSide(to: Offset) = Unit
        override fun endSide() = did("side done")
        override fun holds(at: Offset) = box.contains(at)
        override fun move(from: Offset, to: Offset) = did("moved")
        override fun touched() = did("touched")
        override fun tap(at: Offset, taps: Int) = did("tap $taps")
        override fun end() = did("ended")
        override fun undo() = did("undo")
        override fun redo() = did("redo")
    }

    /** The touches with the interface shown at [size] of its own size. */
    private fun show(size: Float = 1f) = compose.setContent {
        CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density * size)) {
            Box(Modifier.fillMaxSize().testTag("text").textTouches(text, fingerDensity(), 20f))
        }
    }

    private fun drag(from: Offset, by: Offset): List<String> {
        did.clear()
        compose.onNodeWithTag("text").performTouchInput {
            down(from)
            repeat(5) { moveBy(by / 5f) }
            up()
            // the next touch is no second tap
            advanceEventTime(1000)
        }
        compose.waitForIdle()
        return did.toList()
    }

    @Test
    fun aFingerOnAHandleDragsItAndTheTextStays() {
        show()
        assertEquals(listOf("handle END from 330,300", "dragged"), drag(end, Offset(80f, 0f)))
        assertEquals(Offset(410f, 300f), draggedTo)
        assertEquals(listOf("handle START from 250,200", "dragged"), drag(start, Offset(-80f, 0f)))
        // beside its dot, outside the box too (it ended the edit there), and in the box
        assertEquals(listOf("handle END from 330,340", "dragged"), drag(end + Offset(0f, 40f), Offset(80f, 0f)))
        assertEquals(listOf("handle END from 330,262", "dragged"), drag(end - Offset(0f, 38f), Offset(80f, 0f)))
    }

    @Test
    fun aHandleIsNoSmallerForAFingerInASmallerInterface() {
        show(size = 0.5f)
        assertEquals(listOf("handle END from 330,340", "dragged"), drag(end + Offset(0f, 40f), Offset(80f, 0f)))
    }

    @Test
    fun elsewhereTheTextMovesItsSideIsDraggedAndATapOutsideEndsIt() {
        show()
        assertEquals(listOf("touched", "moved"), drag(Offset(450f, 250f), Offset(60f, 30f)))
        assertEquals(listOf("side LEFT", "side done"), drag(left, Offset(-60f, 0f)))
        assertEquals(listOf("ended"), drag(Offset(300f, 500f), Offset.Zero))
        // a tap on a handle is a tap on the text
        assertEquals(listOf("touched", "tap 1"), drag(end, Offset.Zero))
    }
}
