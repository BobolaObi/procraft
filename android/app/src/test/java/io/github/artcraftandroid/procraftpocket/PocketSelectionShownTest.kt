package io.github.artcraftandroid.procraftpocket

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.text.AnnotatedString
import io.github.artcraftandroid.procraft.core.CanvasSessionInterface
import io.github.artcraftandroid.procraft.core.SelectKind
import io.github.artcraftandroid.procraft.core.TouchCommand
import io.github.artcraftandroid.procraft.forgetLanguage
import io.github.artcraftandroid.procraft.ui.ActivityKnown
import io.github.artcraftandroid.procraft.ui.selectionThresholdText
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.lang.reflect.Proxy

/**
 * Discord: the lasso showed nothing on the phone's canvas. The overlay on the screen, drawn and
 * looked at: the freehand path as the finger draws it, a rectangle as it is dragged, each gone once
 * the tool closes or the shape is let go.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w390dp-h844dp-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PocketSelectionShownTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @Before
    fun english() = forgetLanguage()

    private var path = emptyList<Float>()
    private val session = Proxy.newProxyInstance(CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java)) { _, m, _ ->
        when (m.name) {
            "viewMatrix" -> listOf(1f, 0f, 0f, 1f, 0f, 0f)
            "freehandPath" -> path
            "hasSelection", "closeSelectionTool", "settleSelectionShapes", "setSelectHover" -> false
            else -> null
        }
    } as CanvasSessionInterface
    private val selecting = PocketSelecting(nextFrame = { it() })

    /** How many pixels of the interface are not the canvas's white. */
    private fun inked(): Int {
        compose.waitForIdle()
        return compose.runOnUiThread {
            val view = compose.activity.findViewById<android.view.ViewGroup>(android.R.id.content).getChildAt(0)
            val shot = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
            view.draw(Canvas(shot))
            val px = IntArray(shot.width * shot.height)
            shot.getPixels(px, 0, shot.width, 0, 0, shot.width, shot.height)
            px.count { it != -1 }
        }
    }

    @Test
    fun theLassoShowsUnderTheFingerAndARectangleAsItIsDragged() {
        compose.setContent {
            Box(Modifier.fillMaxSize().background(Color.White)) { SelectionOverlay(selecting) }
        }
        assertEquals("the tool closed", 0, inked())
        compose.runOnUiThread { selecting.begin(session) }
        assertEquals("nothing drawn yet", 0, inked())
        path = listOf(60f, 200f, 300f, 200f)
        compose.runOnUiThread { selecting.touched(TouchCommand.FreehandChanged) }
        val first = inked()
        assertTrue("the path: $first pixels", first > 150)
        path = path + listOf(300f, 500f)
        compose.runOnUiThread { selecting.touched(TouchCommand.FreehandChanged) }
        val longer = inked()
        assertTrue("drawn on: $longer pixels after $first", longer > first + 100)
        path = emptyList()
        compose.runOnUiThread {
            selecting.choose(SelectKind.RECTANGLE)
            selecting.touched(TouchCommand.SelectionDrag(50f, 100f, 250f, 300f))
        }
        val dragged = inked()
        assertTrue("the rectangle: $dragged pixels", dragged > 300)
        compose.runOnUiThread { selecting.touched(TouchCommand.SelectionChanged) }
        assertEquals("let go", 0, inked())
        compose.runOnUiThread { selecting.end() }
        assertEquals("the tool closed", 0, inked())
    }

    @Test
    fun theThresholdStandsInTheMessagesCapsule() {
        compose.setContent { PocketTheme(light = false) { MessageCapsule(AnnotatedString(selectionThresholdText(0.6f)), Modifier) } }
        compose.onNodeWithText("Selection Threshold 60.0%").assertExists()
    }
}
