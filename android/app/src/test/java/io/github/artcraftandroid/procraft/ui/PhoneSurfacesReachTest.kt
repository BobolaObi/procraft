package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.forgetLanguage
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * GitHub #609, the rest of the tablet interface on a phone on its side (891 × 411, 800 × 360): what ran past the
 * screen's foot or top unscrolled. The toolbars' popovers (Liquify's modes, the guide's options) stand under the top
 * bar and scroll; Share's formats, the action picker and a light's settings take the room the screen leaves them; and
 * the pages that only stood as tall as a tablet (Advanced cursor, the export settings, Canvas Info's pages, Custom
 * Canvas, About, the text's Design, Animation's settings, Crop's settings, the compact colours) scroll.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class PhoneSurfacesReachTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @Before
    fun english() = forgetLanguage()

    private fun source(name: String) = File("src/main/java/io/github/artcraftandroid/procraft/ui/$name").readText()

    /** Liquify's eight ways in the popover over its button, 81 above the foot of a phone on its side. */
    @Test
    @Config(qualifiers = "w891dp-h411dp-land")
    fun aToolbarsListUnderTheTopBarScrollsToItsLastRow() {
        val ways = listOf("Push", "Twirl Right", "Twirl Left", "Pinch", "Expand", "Crystals", "Edge", "Reconstruct")
        compose.setContent {
            MenuPopover(130.dp, 100.dp, 411.dp - 81.dp, scrolls = true) {
                MenuTitle("Liquify Mode")
                for (w in ways) Box(Modifier.fillMaxWidth().height(44.dp)) { Text(w) }
            }
        }
        // (the popover's tap merges its rows into it: they and the list are found unmerged)
        val title = compose.onNodeWithText("Liquify Mode", useUnmergedTree = true).fetchSemanticsNode()
        val top = with(compose.density) { MenuTopRoom.toPx() }
        assertTrue("the title at ${title.positionInRoot.y} px, under the top bar ($top)", title.positionInRoot.y >= top - 0.5f)
        val last = compose.onNodeWithText("Reconstruct", useUnmergedTree = true)
        last.performScrollTo().assertIsDisplayed()
        val tip = with(compose.density) { (411.dp - 81.dp - 12.dp).toPx() }
        val bottom = last.fetchSemanticsNode().let { it.positionInRoot.y + it.size.height }
        assertTrue("Reconstruct ends at $bottom px, the body above the arrow at $tip", bottom <= tip + 0.5f)
    }

    @Test
    fun shareFormatsTakeTheRoomUnderThem() {
        assertEquals(411f - 69f - 4f, formatsMost(411.dp, 69.dp).value, 0.01f)
        // never less than the title and a row
        assertEquals(95f, formatsMost(100.dp, 69.dp).value, 0.01f)
    }

    @Test
    fun theActionPickerOpensWhereThereIsMoreRoom() {
        // upright on a phone, under the button at its full height; low, over it at its full height (as before)
        val (below, tall) = pickerPlace(400.dp, 450.dp, 891.dp)
        assertTrue(below)
        assertEquals(358.5f, tall.value, 0.01f)
        val (belowLow, tallLow) = pickerPlace(700.dp, 750.dp, 891.dp)
        assertFalse(belowLow)
        assertEquals(358.5f, tallLow.value, 0.01f)
        // on its side, neither has room: the side with more, as tall as it leaves (its rows scrolling)
        val (side, short) = pickerPlace(150.dp, 200.dp, 360.dp)
        assertTrue(side)
        assertEquals(360f - 8f - 200f - 14f, short.value, 0.01f)
        val (over, overTall) = pickerPlace(250.dp, 300.dp, 360.dp)
        assertFalse(over)
        assertEquals(250f - 14f - 8f, overTall.value, 0.01f)
    }

    @Test
    fun aLightsSettingsOpenWhereThereIsMoreRoom() {
        // a tablet: above the light, whole
        val (above, tall) = lightSettingsPlace(800.dp, 20.dp, 1600.dp)
        assertTrue(above)
        assertEquals(347f, tall.value, 0.01f)
        // a phone on its side: below, as tall as the room under it
        val (aboveLow, short) = lightSettingsPlace(200.dp, 20.dp, 411.dp)
        assertFalse(aboveLow)
        assertEquals(411f - 220f - 12f - 12f, short.value, 0.01f)
    }

    /** The pages and popovers that only stood as tall as a tablet now scroll in what the screen leaves them. */
    @Test
    fun thePagesShorterThanTheyAreScroll() {
        assertTrue(source("ActionsPanel.kt").contains("Column(Modifier.kineticVerticalScroll(rememberScrollState()).padding(start = 12.dp, end = 12.dp, top = 8.dp, bottom = 13.dp)) {\n        Text(tr(\"Brush cursor visibility\")"))
        assertTrue(source("AnimatedExportUi.kt").contains("Column(Modifier.weight(1f, fill = false).kineticVerticalScroll(rememberScrollState())) { panel() }"))
        assertTrue(source("CanvasInfoUi.kt").contains("Column(Modifier.kineticVerticalScroll(rememberScrollState()).padding(start = 8.dp, end = 8.dp, top = 17.dp, bottom = 8.dp)"))
        assertTrue(source("CustomCanvasUi.kt").contains("top = 120.dp).kineticVerticalScroll(rememberScrollState())"))
        assertTrue(source("CustomCanvasUi.kt").contains("y = 168.dp).heightIn(max = (maxHeight - 168.dp - 14.dp)"))
        assertTrue(source("ColorPanel.kt").contains("Column(Modifier.weight(1f, fill = false).kineticVerticalScroll(rememberScrollState())) { CompactBody(vm, c, mode) }"))
        assertTrue(source("AdjustmentsUi.kt").contains("modifier = Modifier.padding(PopupShadowRoom).heightIn(max = most), side = ArrowSide.BOTTOM)"))
        val gallery = source("GalleryScreen.kt")
        assertTrue(gallery.contains("Box(Modifier.fillMaxSize().kineticVerticalScroll(rememberScrollState())) {\n        Box(Modifier.fillMaxWidth().height(AboutButtonTop + 38.dp + 24.dp)) {"))
        assertTrue(gallery.contains(".heightIn(max = formatsMost(maxHeight, place.top + down))"))
        assertTrue(gallery.contains("y = 56.5.dp + headerDrop).heightIn(max = (maxHeight - 56.5.dp - headerDrop - 4.dp)"))
        val text = source("TextUi.kt")
        assertEquals(2, Regex("""Modifier\.weight\(1f, fill = false\)\.kineticVerticalScroll\(rememberScrollState\(\)\)""").findAll(text).count())
        val animation = source("AnimationUi.kt")
        assertEquals(2, Regex("""DownPopover\([^\n]*Modifier\.weight\(1f, fill = false\)""").findAll(animation).count())
        assertTrue(animation.contains("Column(Modifier.padding(bottom = Pc.ArrowHeight).kineticVerticalScroll(rememberScrollState())"))
        assertTrue(source("CropUi.kt").contains("Column(Modifier.kineticVerticalScroll(androidx.compose.foundation.rememberScrollState()).padding(10.dp)) {"))
        assertTrue(source("FilterLayerList.kt").contains("heightIn(max = (maxHeight - 74.dp - 12.dp).coerceIn(120.dp, 640.dp))"))
        assertTrue(source("LightingStudioUi.kt").contains(".heightIn(max = tall + Pc.ArrowHeight)"))
        // the toolbars' lists that scroll (Selection's kept ones scroll in a list of their own)
        assertTrue(source("AdjustmentsUi.kt").contains("MenuPopover(centre - left, left, buttonsTop, scrolls = true) {\n                MenuTitle(tr(\"Liquify Mode\"))"))
        assertTrue(source("GuideUi.kt").contains("screenHeight - 98.dp, scrolls = true) {"))
        assertTrue(source("TransformUi.kt").contains("bottom = toolbarButtonsTop(screenHeight), scrolls = true) {"))
    }
}
