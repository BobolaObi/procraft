package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.core.QuickShapeInfo
import io.github.artcraftandroid.procraft.core.QuickShapeKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * #601 on the phone: a stroke held still snaps to a shape, and a second finger landing while it is
 * held makes the shape perfect (the core's quickshape_two_touch_tests.rs, fed as this canvas view
 * feeds it). The QuickShape bar came up at the snap, while the stroke was still held, over the
 * screen's foot: a second finger landing there was the bar's (a tap on its kinds or Done) and never
 * reached the canvas. As measured, the bar comes up as the stroke lifts.
 */
class PocketQuickShapeHeldTest {
    private val dir = "src/main/java/io/github/artcraftandroid/procraftpocket"
    private fun source(name: String) = File("$dir/$name").readText()

    private fun shape(kind: QuickShapeKind) = QuickShapeInfo(kind, listOf(QuickShapeKind.ELLIPSE, QuickShapeKind.CIRCLE), listOf(10f, 20f, 30f, 40f), emptyList())

    /** The bar as the view model reads it at each change: what it shows, the shape held or not. */
    private class Bar {
        var shape: QuickShapeInfo? = null
        var held = false

        fun read(now: QuickShapeInfo?, touching: Boolean): QuickShapeInfo? {
            val was = shape
            shape = now
            held = shapeHeldByTouch(now, was, held, touching)
            return quickShapeBarShape(shape, held)
        }
    }

    @Test
    fun theBarWaitsForTheStrokeThatSnappedToLift() {
        val bar = Bar()
        val ellipse = shape(QuickShapeKind.ELLIPSE)
        val circle = shape(QuickShapeKind.CIRCLE)
        // drawing: no shape yet
        assertNull(bar.read(null, touching = true))
        // held still, it snaps under the finger: no bar yet, the screen's foot is the canvas's
        assertNull("snapped, still held", bar.read(ellipse, touching = true))
        assertTrue(bar.held)
        // a second finger lands (a circle), lifts (still a circle): still held, still no bar
        assertNull("a finger made it a circle", bar.read(circle, touching = true))
        assertNull("that finger lifted", bar.read(circle, touching = true))
        // the stroke lifts: the bar comes up with the shape as it shows
        assertEquals(circle, bar.read(circle, touching = false))
        assertFalse(bar.held)
    }

    @Test
    fun aShapeAlreadyOpenKeepsItsBarWhileItsNodesAreDragged() {
        val bar = Bar()
        val ellipse = shape(QuickShapeKind.ELLIPSE)
        bar.read(ellipse, touching = true)
        assertEquals(ellipse, bar.read(ellipse, touching = false))
        // Edit's node dragged: the bar stays up
        val moved = shape(QuickShapeKind.ELLIPSE).copy(handles = listOf(12f, 20f, 30f, 40f))
        assertEquals(moved, bar.read(moved, touching = true))
        assertEquals(moved, bar.read(moved, touching = false))
        // kept (Done, or the next stroke): no shape, no bar, and the next snap waits for its lift again
        assertNull(bar.read(null, touching = false))
        assertNull(bar.read(ellipse, touching = true))
        // a shape made with no touch on the canvas (QuickMenu's QuickShape stroke) shows at once
        val other = Bar()
        assertEquals(ellipse, other.read(ellipse, touching = false))
    }

    /**
     * With QuickMenu on, a finger's second quick tap opens it and paints nothing. The fingers tapped
     * on a held shape (each landing while the stroke is down) are no taps of its: the canvas view
     * hands them on, and the stroke's lift after them opens nothing either.
     */
    @Test
    fun fingersTappedOnAHeldShapeNeverOpenQuickMenu() {
        val taps = DoubleTaps()
        // the stroke: down, drawn far, held
        taps.down(100f, 100f, 0L, isFinger = true)
        taps.move(400f, 300f, slop = 24f)
        // three quick taps of a second finger while it is held (their landings join the touch)
        repeat(3) { taps.join() }
        assertFalse("the stroke's lift", taps.up(1900L, near = 60f))
        // a tap just after, where the stroke lifted: the first of a pair, not the second
        taps.down(400f, 300f, 2000L, isFinger = true)
        assertFalse(taps.up(2060L, near = 60f))
    }

    @Test
    fun theViewModelAndTheScreenGoByIt() {
        val vm = source("PocketViewModel.kt")
        val read = vm.substringAfter("private fun readShape(").substringBefore("\n    }")
        assertTrue(read, read.contains("shapeHeldByTouch(quickShape, was, quickShapeHeld, canvasTouching())"))
        val bar = source("PocketQuickShape.kt").substringAfter("fun BoxWithConstraintsScope.QuickShapeBar(").substringBefore("val c =")
        assertTrue(bar, bar.contains("quickShapeBarShape(vm.quickShape, vm.quickShapeHeld) ?: return"))
        // the canvas view says it holds no touch before the lift's changes are read
        val view = source("PocketCanvasView.kt")
        val touch = view.substringAfter("override fun onTouchEvent(").substringBefore("override fun onHoverEvent(")
        assertTrue(touch.indexOf("touching = ") in 0 until touch.indexOf("obey(out)"))
        assertTrue(touch.contains("onChanged()"))
    }
}
