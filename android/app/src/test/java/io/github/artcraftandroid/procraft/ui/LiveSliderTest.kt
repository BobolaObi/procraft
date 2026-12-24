package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.TouchInjectionScope
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import kotlin.math.roundToInt

/**
 * The user, of the interface's size: "while im dragging let the interface move freely except that
 * slider ... only make the slider size down once I let go". Here a slider from 75 to 125 % sizes what
 * it stands in as it is dragged, itself apart.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w1280dp-h800dp-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LiveSliderTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    private var size by mutableFloatStateOf(1f)
    private val steps = mutableListOf<Float>()
    private val kept = mutableListOf<Float>()

    /** The slider 300 wide, 100 in and 150 down, in an interface [size] as big. */
    private fun show() {
        val menus = MenuLayer()
        compose.setContent {
            val own = LocalDensity.current.density
            CompositionLocalProvider(LocalDensity provides Density(own * size, 1f), LocalMenuLayer provides menus) {
                Box(Modifier.fillMaxSize()) {
                    Column(Modifier.padding(start = 100.dp, top = 100.dp).width(300.dp)) {
                        Box(Modifier.height(50.dp)) { Text("the rest", Modifier.testTag("rest")) }
                        LiveSlideRow(
                            "Size", size,
                            shown = { "${(it * 100).roundToInt()}%" }, along = { (it - 0.75f) / 0.5f }, at = { ((0.75f + it * 0.5f) * 100).roundToInt() / 100f },
                            onStep = { steps += it; size = it }, onSet = { kept += it; size = it },
                        )
                    }
                    MenuLayerHost(menus)
                }
            }
        }
        compose.waitForIdle()
    }

    private fun rest(): Rect = compose.onNodeWithTag("rest").fetchSemanticsNode().boundsInWindow
    private fun slider(): Rect = compose.onNodeWithText("Size").fetchSemanticsNode().boundsInWindow

    /** Where on the window the slider, as it is at 100 %, has [percent]. */
    private fun finger(percent: Int) = Offset(100f + 16f + (300f - 32f) * (percent - 75) / 50f, 190f)

    private fun touch(what: TouchInjectionScope.() -> Unit) {
        compose.onRoot().performTouchInput(what)
        compose.waitForIdle()
    }

    /** The slider taken at 100 % and dragged a little, past where a drag begins. */
    private fun take() = touch {
        down(finger(100))
        moveBy(Offset(-40f, 0f))
    }

    @Test
    fun theRestSizesAsItIsDraggedAndTheSliderOnlyOnceLetGo() {
        show()
        val (rest, slider) = rest() to slider()
        take()
        var last = rest()
        assertNotEquals("the rest goes with the first step", rest, last)
        for (percent in listOf(90, 82, 75, 75, 88, 100, 112, 125, 100, 80)) {
            touch { moveTo(finger(percent)) }
            // the value by the finger alone, wherever the row it is in went meanwhile, and the same coming back
            assertEquals("$percent", percent / 100f, size, 0.011f)
            val now = rest()
            assertEquals("the rest at $percent", rest.left * size, now.left, 1.5f)
            assertEquals(rest.height * size, now.height, 2.5f)
            assertEquals("the slider stays at $percent", slider, slider())
            last = now
        }
        assertTrue("nothing kept yet", kept.isEmpty())
        // a finger resting sets nothing off
        val before = steps.size
        compose.mainClock.advanceTimeBy(500)
        compose.waitForIdle()
        assertEquals(before, steps.size)
        touch { up() }
        assertEquals("kept once", listOf(size), kept)
        assertEquals(0.8f, size, 0.011f)
        // let go, it is as big as the rest
        assertEquals(slider.left * size, slider().left, 2.5f)
        assertEquals(slider.height * size, slider().height, 2.5f)
        assertEquals(last, rest())
    }

    @Test
    fun aCancelledTouchGoesBackAndKeepsNothing() {
        show()
        val (rest, slider) = rest() to slider()
        take()
        touch { moveTo(finger(80)) }
        assertNotEquals(rest, rest())
        touch { cancel() }
        assertEquals(1f, size, 0f)
        assertTrue(kept.isEmpty())
        assertEquals(rest, rest())
        assertEquals(slider, slider())
    }

    @Test
    fun aTapSetsItOnce() {
        show()
        touch {
            down(finger(90))
            up()
        }
        assertEquals(1, kept.size)
        assertEquals(0.9f, size, 0.011f)
        assertTrue(steps.isEmpty())
    }

    @Test
    fun aStepIsKeptOnlyAsTheSliderIsLetGo() {
        val model = File("src/main/java/io/github/artcraftandroid/procraft/canvas/CanvasViewModel.kt").readText()
        val step = model.substringAfter("fun showPluginSlider(").substringBefore("\n    }\n")
        assertTrue(step.contains("plugins.setSlider(slider.key, value)") && !step.contains("interfacePrefs"))
        val panel = File("src/main/java/io/github/artcraftandroid/procraft/ui/ActionsPanel.kt").readText()
        assertTrue(panel.contains("PluginSliderRow(control.control, vm::showPluginSlider, vm::setPluginSlider)"))
    }

    @Test
    fun onlyAPluginsColourHasABrightnessSliderUnderTheDisc() {
        val with = File("src/main/java").walk().filter { it.extension == "kt" && it.readText().contains("brightnessSlider = true") }.map { it.name }.toList()
        assertEquals(listOf("PluginColour.kt"), with)
        val panel = File("src/main/java/io/github/artcraftandroid/procraft/ui/ColorPanel.kt").readText()
        // the app's own Colors panel and the other compact pickers: as they were
        assertEquals(1, Regex("BrightnessUnderDisc\\(c\\)").findAll(panel).count())
        assertTrue(panel.contains("if (brightnessSlider && mode == ColorMode.DISC) BrightnessUnderDisc(c)"))
        assertTrue(panel.contains("before: Int? = null, brightnessSlider: Boolean = false,"))
        // its hue and saturation stay as they are, down to black too
        assertTrue(panel.contains("SliderRow(c.brightness, listOf(Color.Black, hsvColor(c.hue, c.saturation, 1f))) { c.setHsv(c.hue, c.saturation, it) }"))
    }
}
