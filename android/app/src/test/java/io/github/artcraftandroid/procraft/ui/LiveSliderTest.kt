package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.graphics.Canvas as AndroidCanvas
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Paint
import kotlin.math.ceil
import kotlinx.coroutines.CompletableDeferred
import android.app.Application
import android.graphics.Bitmap
import androidx.activity.ComponentActivity
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.InterfacePart
import io.github.artcraftandroid.procraft.core.SizeDragInterface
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
import java.io.File
import kotlin.math.abs
import kotlin.math.roundToInt

/** What the slider sizes, counting how often it is composed. */
@Composable
private fun Rest(composed: IntArray) {
    SideEffect { composed[0]++ }
    Text("the rest", Modifier.testTag("rest"))
}

/**
 * A slider that sizes what it stands in, from 75 to 125 % as it is dragged: the rest follows it smoothly, on no step,
 * while the slider stays as it was in a small floating window, and all of it is laid out once, as it is let go.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w1280dp-h800dp-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LiveSliderTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    /** What the size shown goes by (the core's: see its own tests), here at most [PACE] a frame. */
    private inner class Drag(private val of: InterfacePart?) : SizeDragInterface {
        private var goal = size
        private var shown = size
        override fun part() = of
        override fun aim(value: Float) { goal = value }
        override fun shown(seconds: Float): Float {
            shown += (goal - shown).coerceIn(-PACE, PACE)
            if (abs(goal - shown) < 1e-4f) shown = goal
            sizes += shown
            return shown
        }
        override fun there() = shown == goal
        override fun valueAt(along: Float) = ((0.75f + along * 0.5f) * 1000).roundToInt() / 1000f
    }

    private var size by mutableFloatStateOf(1f)
    private var part: InterfacePart? = null
    private var sizing = true
    private var lifts = true
    private var starts: Float? = 1f
    private var scrolled = false
    private val list = ScrollState(500)
    private val sizes = mutableListOf<Float>()
    private val steps = mutableListOf<Float>()
    private val kept = mutableListOf<Float>()
    private val composed = IntArray(1)
    private var wide = 0f

    /** Where the slider's window is while it has one. */
    private val windows = MenuLayer()

    @After
    fun letGo() {
        Pc.heldSize = null
        Pc.heldPart = null
        Pc.partScales = InterfacePart.entries.map { 1f }
        Pc.sizeLetGo = null
    }

    /** The slider 300 wide, 100 in and 150 down, in an interface [size] as big. */
    private fun show() {
        compose.setContent {
            ProCraftTheme(if (part == null) size else 1f) {
                CompositionLocalProvider(LocalHeldLayer provides windows) {
                    Box(Modifier.fillMaxSize()) {
                        BoxWithConstraints(Modifier.fillMaxSize().drawnAtHeldSize()) {
                            wide = maxWidth.value
                            val p = part
                            if (p == null) {
                                Content(Modifier.padding(start = 100.dp, top = 100.dp))
                            } else {
                                PartScaled(p, drawn = true) { Content(Modifier.offset { IntOffset(100, 100) }.drawnAtHeldPart(p)) }
                            }
                        }
                        MenuLayerHost(windows)
                    }
                }
            }
        }
        compose.waitForIdle()
    }

    @Composable
    private fun Content(at: Modifier) = Column(at.width(300.dp).then(if (scrolled) Modifier.height(400.dp).kineticVerticalScroll(list) else Modifier)) {
        // (scrolled past, the slider where it is with none of it)
        if (scrolled) Spacer(Modifier.height(500.dp))
        Box(Modifier.height(50.dp)) {
            Rest(composed)
        }
        LiveSlideRow(
            "Size", size,
            shown = { "${(it * 100).roundToInt()}%" }, along = { (it - 0.75f) / 0.5f }, at = { ((0.75f + it * 0.5f) * 100).roundToInt() / 100f },
            onStep = { steps += it; size = it }, onSet = { kept += it; size = it },
            // (the core's: see its own tests)
            onKnob = { x, y, width, along -> abs(x - 16f - along * (width - 32f)) <= KnobReach.value && y > 23f },
            lifts = lifts, resetsTo = starts,
            sizing = { if (sizing) Drag(part) else null },
            onSize = {
                kept += it
                size = it
                part?.let { p -> Pc.partScales = InterfacePart.entries.map { e -> if (e == p) it else 1f } }
            },
        )
        if (scrolled) Spacer(Modifier.height(1000.dp))
    }

    private fun rest(): Rect = compose.onNodeWithTag("rest").fetchSemanticsNode().boundsInWindow
    private fun slider(): Rect = compose.onNodeWithText("Size").fetchSemanticsNode().boundsInWindow

    /** Where on the window the slider, as it is at 100 %, has [percent]. */
    private fun finger(percent: Int) = Offset(100f + 16f + (300f - 32f) * (percent - 75) / 50f, 190f)

    /** The same as the slider is drawn now. */
    private fun fingerNow(percent: Int) = finger(percent) * (Pc.heldSize ?: size)

    private fun touch(what: TouchInjectionScope.() -> Unit) {
        compose.onRoot().performTouchInput(what)
        compose.waitForIdle()
    }

    /** The slider taken at 100 % and dragged a little, past where a drag begins. */
    private fun take() = touch {
        down(fingerNow(100))
        moveBy(Offset(-40f, 0f))
    }

    private fun near(what: String, expected: Rect, now: Rect, by: Float) {
        assertEquals("$what: left", expected.left, now.left, by)
        assertEquals("$what: top", expected.top, now.top, by)
        assertEquals("$what: height", expected.height, now.height, by)
    }

    @Test
    fun theRestFollowsSmoothlyAndThePluginIsToldOnceAsTheSliderIsLetGo() {
        show()
        val (rest, slider) = rest() to slider()
        val before = composed[0]
        take()
        near("the slider as it is taken", slider, slider(), 0.6f)
        assertEquals("in its window", 1, windows.entries.size)
        for (percent in listOf(90, 82, 75, 75, 88, 100, 112, 125, 100, 80)) {
            touch { moveTo(finger(percent)) }
            val k = sizes.last()
            // by the finger alone, wherever the row went meanwhile, on no step
            assertEquals("$percent", percent / 100f, k, 0.003f)
            near("the rest at $percent", Rect(rest.left * k, rest.top * k, rest.right * k, rest.bottom * k), rest(), 1f)
            assertEquals("the room it is laid out in at $percent", 1280f / k, wide, 1f)
            near("the slider stays at $percent", slider, slider(), 0.6f)
        }
        assertTrue("no frame leaps", sizes.zipWithNext().all { (a, b) -> abs(a - b) <= PACE + 1e-4f })
        assertTrue("${sizes.size} sizes shown", sizes.toSet().size > 60)
        assertTrue("sizes between whole percents", sizes.any { abs(it * 100 - (it * 100).roundToInt()) > 0.1f })
        assertEquals("nothing in it composed again for that", before, composed[0])
        assertTrue("no plugin told, nothing kept", steps.isEmpty() && kept.isEmpty())
        val last = rest()
        touch { up() }
        assertEquals("once", listOf(size), kept)
        assertTrue(steps.isEmpty())
        assertEquals(0.8f, size, 0.003f)
        assertNull(Pc.heldSize)
        assertTrue(windows.entries.isEmpty())
        // laid out at it for real, all is where it was drawn, and the slider with the rest
        near("the rest as let go", last, rest(), 1f)
        assertEquals("all told the new room", 1280f / size, wide, 1f)
        assertEquals(slider.left * size, slider().left, 1.5f)
        assertEquals(slider.top * size, slider().top, 1.5f)
    }

    /** Scrolled down, the list has the same rows where they were drawn as the slider is let go, and back at 100 %. */
    private fun staysAtItsRows() {
        scrolled = true
        show()
        val first = rest()
        for (percent in listOf(80, 118)) {
            take()
            touch { moveTo(finger(percent)) }
            val held = rest()
            touch { up() }
            assertEquals(percent / 100f, size, 0.003f)
            near("let go at $percent", held, rest(), 1.5f)
            compose.runOnIdle {
                size = 1f
                Pc.partScales = InterfacePart.entries.map { 1f }
            }
            compose.waitForIdle()
            near("back from $percent", first, rest(), 2f)
        }
    }

    @Test
    fun aListScrolledDownStaysAtItsRowsAsTheSizeIsLetGo() = staysAtItsRows()

    @Test
    fun aListScrolledDownStaysAtItsRowsAsAPartsSizeIsLetGo() {
        part = InterfacePart.PANELS
        staysAtItsRows()
    }

    @Test
    fun aPartSizesTheSameWay() {
        part = InterfacePart.PANELS
        show()
        val (rest, slider) = rest() to slider()
        val before = composed[0]
        // (all but where it is placed in the window goes with its size)
        fun at(k: Float) = Rect(100f + (rest.left - 100f) * k, 100f + (rest.top - 100f) * k, 100f + (rest.right - 100f) * k, 100f + (rest.bottom - 100f) * k)
        take()
        for (percent in listOf(80, 120, 77)) {
            touch { moveTo(finger(percent)) }
            assertEquals(percent / 100f, Pc.partScale(InterfacePart.PANELS), 0.003f)
            assertNull(Pc.heldSize)
            near("the slider stays at $percent", slider, slider(), 0.6f)
            near("the rest at $percent", at(percent / 100f), rest(), 1f)
        }
        assertEquals("nothing in it composed again for that", before, composed[0])
        assertTrue(kept.isEmpty())
        val last = rest()
        touch { up() }
        assertEquals(listOf(size), kept)
        assertNull(Pc.heldPart)
        near("the rest as let go", last, rest(), 1f)
        assertEquals(100f + (slider.left - 100f) * size, slider().left, 1.5f)
        assertTrue(sizes.zipWithNext().all { (a, b) -> abs(a - b) <= PACE + 1e-4f })
    }

    @Test
    fun aCancelledTouchEasesBackAndTellsNothing() {
        show()
        val (rest, slider) = rest() to slider()
        take()
        touch { moveTo(finger(80)) }
        assertTrue(rest != rest())
        sizes.clear()
        touch { cancel() }
        assertTrue("eased", sizes.size > 5 && sizes.zipWithNext().all { (a, b) -> b >= a })
        assertEquals(1f, size, 0f)
        assertTrue(kept.isEmpty() && steps.isEmpty())
        assertNull(Pc.heldSize)
        assertEquals(rest, rest())
        assertEquals(slider, slider())
    }

    @Test
    fun aTapGlidesThereAndTellsOnce() {
        show()
        touch {
            down(finger(90))
            up()
        }
        assertEquals(1, kept.size)
        assertEquals(0.9f, size, 0.003f)
        assertTrue(steps.isEmpty())
        assertTrue("eased", sizes.size > 5)
        // and taken again before it is there, it goes on from where it is
        compose.mainClock.autoAdvance = false
        compose.onRoot().performTouchInput {
            down(fingerNow(120))
            up()
        }
        repeat(4) { compose.mainClock.advanceTimeByFrame() }
        compose.mainClock.autoAdvance = true
        touch {
            down(fingerNow(110))
            up()
        }
        assertEquals(listOf(0.9f, 1.2f, 1.1f), kept.map { (it * 100).roundToInt() / 100f })
        assertNull(Pc.heldSize)
    }

    @Test
    fun aSliderThatSizesNothingIsToldEachValueAndKeptOnce() {
        sizing = false
        show()
        take()
        touch { moveTo(finger(80)) }
        assertEquals(0.8f, steps.last(), 0.011f)
        assertTrue(kept.isEmpty())
        val told = steps.size
        compose.mainClock.advanceTimeBy(500)
        compose.waitForIdle()
        assertEquals("a finger resting sets nothing off", told, steps.size)
        touch { up() }
        assertEquals(listOf(size), kept)
        take()
        touch { cancel() }
        assertEquals(kept.last(), size, 0f)
        assertEquals(1, kept.size)
    }

    @Test
    fun aSliderThatDoesNotLiftStaysInItsRowAndStillShowsWhatItSets() {
        lifts = false
        show()
        val (rest, slider) = rest() to slider()
        take()
        for (percent in listOf(90, 80, 110)) {
            touch { moveTo(finger(percent)) }
            val k = percent / 100f
            assertEquals(k, sizes.last(), 0.003f)
            // its row goes with the rest, it is in no window of its own
            near("the rest at $percent", Rect(rest.left * k, rest.top * k, rest.right * k, rest.bottom * k), rest(), 1f)
            near("the slider at $percent", Rect(slider.left * k, slider.top * k, slider.right * k, slider.bottom * k), slider(), 1f)
            compose.onNodeWithText("$percent%").assertExists()
            assertTrue(windows.entries.isEmpty())
        }
        assertTrue(kept.isEmpty())
        touch { up() }
        assertEquals(listOf(size), kept)
        assertEquals(1.1f, size, 0.003f)
        assertNull(Pc.heldSize)
    }

    @Test
    fun aDoubleTapOnTheKnobTakesItBackToItsStartAtOnce() {
        size = 1.25f
        show()
        val twice = { percent: Int, apart: Long ->
            compose.mainClock.advanceTimeBy(1000)
            touch {
                repeat(2) {
                    down(finger(percent) * size)
                    up()
                    advanceEventTime(apart)
                }
            }
        }
        // on the knob a tap does nothing, no window either, nor do two slow ones
        touch { down(finger(125) * size) }
        assertTrue(windows.entries.isEmpty())
        touch { up() }
        twice(125, 1000)
        assertTrue("$kept", kept.isEmpty() && steps.isEmpty() && sizes.isEmpty())
        twice(125, 80)
        assertEquals("once, at 100 %", listOf(1f), kept)
        assertTrue("at once, by no size between and no window", sizes.isEmpty() && steps.isEmpty())
        assertNull(Pc.heldSize)
        compose.onNodeWithText("100%").assertExists()
        assertEquals(1280f, wide, 1f)
        assertTrue(windows.entries.isEmpty())
        // beside the knob a tap sends it there, as ever, and the next, on the knob now, does nothing
        kept.clear()
        twice(90, 80)
        assertEquals(listOf(0.9f), kept.map { (it * 100).roundToInt() / 100f })
    }

    @Test
    fun aSliderWithNoStartIgnoresADoubleTap() {
        starts = null
        sizing = false
        size = 0.9f
        show()
        touch {
            repeat(2) {
                down(fingerNow(90))
                up()
                advanceEventTime(80)
            }
        }
        assertTrue(kept.isEmpty() && steps.isEmpty())
    }

    @Test
    fun aDragBegunWithTheSecondTapIsADrag() {
        lifts = false
        size = 0.9f
        sizing = false
        show()
        touch {
            down(fingerNow(90))
            up()
            advanceEventTime(80)
            down(fingerNow(90))
            moveBy(Offset(-40f, 0f))
            moveTo(finger(80) * 0.9f)
        }
        assertEquals(0.8f, steps.last(), 0.011f)
        assertTrue("not back at its start", kept.isEmpty() && steps.none { it > 0.9f })
        touch { up() }
        assertEquals(1, kept.size)
        assertEquals(0.8f, size, 0.011f)
    }

    @Test
    fun theSlidersWindowIsRoundItsRowAndWholeOnTheScreen() {
        val density = Density(2f, 1f)
        val screen = Size(2000f, 1200f)
        // the same room on every side of it
        assertEquals(Rect(384f, 384f, 1016f, 556f), heldWindow(Rect(400f, 400f, 1000f, 540f), screen, density))
        for (row in listOf(Rect(0f, 0f, 600f, 140f), Rect(1400f, 1060f, 2000f, 1200f), Rect(-300f, 1190f, 300f, 1330f))) {
            val at = heldWindow(row, screen, density)
            assertTrue("$row: $at", at.left >= 8f && at.top >= 8f && at.right <= 1992f && at.bottom <= 1192f)
            assertEquals(Size(632f, 172f), at.size)
        }
        val look = File("src/main/java/io/github/artcraftandroid/procraft/ui/Popover.kt").readText().substringAfter("internal fun WindowLook(").substringBefore("\n}\n")
        assertTrue("the floating windows' own body", look.contains("PopoverBody(") && look.contains("Pc.PopoverCorner") && look.contains("window = true"))
    }

    /**
     * The window has the very colour the row has on its card, from the first frame to the last, and nothing on it but
     * the slider: on a frosted panel in the dark, on a solid one and in the light.
     */
    @Test
    fun theSlidersWindowIsTheColourItsRowIs() {
        val frost = Backdrops { _, _ -> }
        frost.copy = { at ->
            CompletableDeferred(
                Behind(ImageBitmap(ceil(at.width).toInt(), ceil(at.height).toInt()).also { AndroidCanvas(it).drawRect(at.translate(-at.topLeft), Paint().apply { color = CANVAS }) }, Offset.Zero),
            )
        }
        var panel by mutableStateOf(Pc.PopoverFrost)
        val held = MenuLayer()
        compose.setContent {
            ProCraftTheme(1f) {
                CompositionLocalProvider(LocalHeldLayer provides held, LocalBackdrops provides frost, LocalPanelPaint provides panel) {
                    Box(Modifier.fillMaxSize().background(CANVAS)) {
                        Box(Modifier.offset(80.dp, 80.dp).size(400.dp, 300.dp).background(panel).background(Pc.ActionsGroup)) {
                            Content(Modifier.padding(start = 20.dp, top = 20.dp))
                        }
                        MenuLayerHost(held)
                    }
                }
            }
        }
        val wrong = mutableListOf<String>()
        try {
            for ((lit, paint) in listOf(false to 0xDE1E1E1E, false to 0xFF1E1E1E, true to 0xFFE6E6E6)) {
                Pc.light = lit
                panel = Color(paint)
                compose.waitForIdle()
                // in the row, clear of its label, its value and the track; then under the row, and by its corner: on its
                // card until the window is out, the window's shadow going over them on the way
                val spots = listOf(250 to 160, 250 to 153, 200 to 160, 250 to 215, 104 to 156)
                fun colours(): List<Color> {
                    val shot = Bitmap.createBitmap(700, 500, Bitmap.Config.ARGB_8888)
                    compose.runOnUiThread { compose.activity.window.decorView.draw(android.graphics.Canvas(shot)) }
                    return spots.map { (x, y) -> Color(shot.getPixel(x, y)) }
                }
                val row = colours()
                assertEquals("one colour", 1, row.toSet().size)
                compose.mainClock.autoAdvance = false
                compose.onRoot().performTouchInput {
                    down(finger(100))
                    moveBy(Offset(-40f, 0f))
                }
                // all the way up, and back
                fun each(what: String, among: Int) {
                    val off = Array(spots.size) { mutableListOf<Int>() }
                    repeat(30) {
                        compose.mainClock.advanceTimeByFrame()
                        for ((spot, colour) in row.zip(colours()).withIndex()) {
                            val (was, now) = colour
                            off[spot] += listOf(now.red - was.red, now.green - was.green, now.blue - was.blue).maxBy { abs(it) }.let { (it * 255f).roundToInt() }
                        }
                    }
                    println("$what, light $lit, ${panel.alpha}: " + spots.zip(off).joinToString { (at, by) -> "$at $by" })
                    for (spot in 0 until among) wrong += off[spot].filter { abs(it) > 1 }.map { "$what, light $lit, ${panel.alpha}, ${spots[spot]}: $it" }
                }
                each("lifting", among = 3)
                compose.onRoot().performTouchInput { moveBy(Offset(40f, 0f)) }
                each("held", among = 5)
                compose.onRoot().performTouchInput { up() }
                each("let go", among = 3)
                compose.mainClock.autoAdvance = true
                compose.waitForIdle()
            }
        } finally {
            Pc.light = false
        }
        assertEquals("shades off the row's", emptyList<String>(), wrong)
        assertTrue(File("src/main/java/io/github/artcraftandroid/procraft/ui/LiveSlider.kt").readText().let { !it.contains("Grabber") })
    }

    @Test
    fun aSizeIsKeptOnlyAsTheSliderIsLetGo() {
        val model = File("src/main/java/io/github/artcraftandroid/procraft/canvas/CanvasViewModel.kt").readText()
        val step = model.substringAfter("fun showPluginSlider(").substringBefore("\n    }\n")
        assertTrue(step.contains("plugins.setSlider(slider.key, value)") && !step.contains("interfacePrefs"))
        val panel = File("src/main/java/io/github/artcraftandroid/procraft/ui/ActionsPanel.kt").readText()
        assertTrue(panel.contains("sizing = { if (slider.live) vm.sizeDrag(slider) else null }, onSize = { vm.setPluginSize(slider, it) }"))
        // the canvas isn't drawn at another size with the interface
        val root = File("src/main/java/io/github/artcraftandroid/procraft/ui/AppRoot.kt").readText()
        assertTrue(root.indexOf("CanvasSurfaceView(it, vm)") < root.indexOf("private fun OverTheCanvas("))
        assertEquals(1, Regex("drawnAtHeldSize\\(\\)").findAll(root).count())
    }

    private companion object {
        /** The most the size shown moves in a frame here. */
        const val PACE = 0.004f
        val CANVAS = Color(0xFF40B040)
    }
}
