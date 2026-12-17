package io.github.artcraftandroid.procraft.ui

import android.app.Application
import android.graphics.Bitmap
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Canvas
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.drawscope.CanvasDrawScope
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import io.github.artcraftandroid.procraft.forgetLanguage
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File

/** What a selection being made shows over the canvas, drawn and looked at: one drawing for the full interface and the phone's. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class SelectionMarksTest {
    private val grey = 0xFF808080.toInt()
    private val dot = 0xFFC7C7C7.toInt()

    @Before
    fun english() = forgetLanguage()

    /** [m] drawn on a 200-pixel grey square, 2 pixels a dp: dark dashes and light gaps both show on it. */
    private fun drawn(m: SelectionMarks, bars: List<Float> = emptyList()): Bitmap {
        val image = ImageBitmap(200, 200)
        CanvasDrawScope().draw(Density(2f), LayoutDirection.Ltr, Canvas(image), Size(200f, 200f)) {
            drawRect(Color(grey))
            selectionMarks(m, bars)
        }
        return image.asAndroidBitmap()
    }

    /** Whether something is drawn at (x, y) or a pixel beside it. */
    private fun Bitmap.marked(x: Int, y: Int) = (-1..1).any { dx -> (-1..1).any { dy -> getPixel(x + dx, y + dy) != grey } }

    /** Whether the whole line between two points is drawn (the ends left out: a dot or a node may lie there). */
    private fun Bitmap.lined(x0: Int, y0: Int, x1: Int, y1: Int) =
        (2..18).all { k -> marked(x0 + (x1 - x0) * k / 20, y0 + (y1 - y0) * k / 20) }

    private fun light(argb: Int) = (argb shr 8) and 0xFF

    private val corner = listOf(Offset(20f, 20f), Offset(160f, 20f), Offset(160f, 120f))

    @Test
    fun theFreehandPathIsDashedWithADotOnItsFirstPoint() {
        val shown = drawn(SelectionMarks(path = corner))
        assertTrue("the first side", shown.lined(20, 20, 160, 20))
        assertTrue("the second side", shown.lined(160, 20, 160, 120))
        // dark dashes over light ones: both seen along it
        val along = (40..150).map { light(shown.getPixel(it, 20)) }
        assertTrue("no dark dash: ${along.min()}", along.min() < 90)
        assertTrue("no light dash: ${along.max()}", along.max() > 160)
        // the dot to close it on, 5.5 in radius; the path still open
        assertEquals(dot, shown.getPixel(20, 20))
        assertEquals(dot, shown.getPixel(29, 20))
        assertFalse("the path is drawn closed", shown.marked(90, 70))
        // tapped once: the dot alone
        assertEquals(dot, drawn(SelectionMarks(path = corner.take(1))).getPixel(20, 20))
    }

    @Test
    fun aShapeJoinedIsDashedAllTheWayRound() {
        val shown = drawn(SelectionMarks(outlines = listOf(corner, listOf(Offset(10f, 150f), Offset(60f, 150f), Offset(60f, 190f)))))
        assertTrue(shown.lined(20, 20, 160, 20))
        assertTrue("not closed", shown.marked(90, 70))
        assertTrue("the second shape", shown.lined(10, 150, 60, 150))
        assertFalse("a dot on it", shown.getPixel(20, 24) == dot)
    }

    @Test
    fun theDraggedRectangleAndEllipseShow() {
        // dragged up and to the left: the same shape
        for (drag in listOf(Offset(30f, 40f) to Offset(170f, 140f), Offset(170f, 140f) to Offset(30f, 40f))) {
            val rectangle = drawn(SelectionMarks(drag = drag))
            for ((a, b) in listOf((30 to 40) to (170 to 40), (170 to 40) to (170 to 140), (170 to 140) to (30 to 140), (30 to 140) to (30 to 40))) {
                assertTrue("$a to $b", rectangle.lined(a.first, a.second, b.first, b.second))
            }
            val ellipse = drawn(SelectionMarks(drag = drag, ellipse = true))
            for ((x, y) in listOf(100 to 40, 170 to 90, 100 to 140, 30 to 90)) assertTrue("the ellipse at $x, $y", ellipse.marked(x, y))
            // the rectangle's edges by its corners: off the ellipse
            for ((x, y) in listOf(40 to 40, 30 to 50, 160 to 140)) assertFalse("the ellipse at its box's $x, $y", ellipse.marked(x, y))
        }
    }

    @Test
    fun theColourPickedHasACrossAndThePenItsMark() {
        val cross = drawn(SelectionMarks(picked = Offset(100f, 100f)))
        assertTrue(cross.lined(85, 100, 115, 100) && cross.lined(100, 85, 100, 115))
        assertFalse(cross.marked(120, 100))
        // the mark: bars round a gap, where they are given
        val mark = drawn(SelectionMarks(hover = Offset(100f, 100f)), listOf(-10f, 0f, -4.5f, 0f, 4.5f, 0f, 10f, 0f))
        assertTrue(mark.marked(86, 100) && mark.marked(114, 100))
        assertFalse("its gap", mark.marked(100, 100))
    }

    @Test
    fun theStrokesTakenHaveTheirBoxWithANodeOnEachCorner() {
        val box = listOf(Offset(40f, 40f), Offset(150f, 40f), Offset(150f, 110f), Offset(40f, 110f))
        val shown = drawn(SelectionMarks(taken = box))
        for (c in box) assertEquals(0xFF0171EA.toInt(), shown.getPixel(c.x.toInt(), c.y.toInt()))
        assertTrue(shown.lined(60, 40, 130, 40) && shown.lined(40, 60, 40, 90))
    }

    @Test
    fun nothingBeingMadeNothingShows() {
        val shown = drawn(SelectionMarks())
        assertTrue((0 until 200).all { y -> (0 until 200).all { x -> shown.getPixel(x, y) == grey } })
    }

    @Test
    fun theThresholdIsSaidWithOneDecimal() {
        assertEquals("Selection Threshold 45.3%", selectionThresholdText(0.4531f))
        assertEquals("Selection Threshold 100.0%", selectionThresholdText(1f))
    }

    @Test
    fun theFullInterfaceDrawsItsOwnWithThis() {
        val overlay = File("src/main/java/io/github/artcraftandroid/procraft/ui/SelectionUi.kt").readText().substringAfter("fun SelectionOverlay(")
        assertTrue(overlay.contains("SelectionMarksOver {"))
        for (mark in listOf("path = path", "drag = drag", "ellipse = vm.selectionKind == SelectionKind.ELLIPSE", "outlines = outlines", "taken = if (taken.size == 8)", "picked = threshold?.first", "hover = mark")) {
            assertTrue(mark, overlay.contains(mark))
        }
        assertTrue(overlay.contains("Text(selectionThresholdText(t)"))
    }
}
