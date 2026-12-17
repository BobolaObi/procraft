package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.geometry.Offset
import io.github.artcraftandroid.procraft.core.CanvasSessionInterface
import io.github.artcraftandroid.procraft.core.SelectKind
import io.github.artcraftandroid.procraft.core.SelectTouch
import io.github.artcraftandroid.procraft.core.SelectionDisplay
import io.github.artcraftandroid.procraft.core.SelectionJoin
import io.github.artcraftandroid.procraft.core.TouchCommand
import io.github.artcraftandroid.procraft.ui.SelectionMarks
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.lang.reflect.Proxy

/**
 * Discord: the lasso showed nothing on the phone's canvas while it was drawn (nor did a rectangle
 * until it was let go), so Freehand looked broken: lifted, its path waits open for a tap on its
 * first point, which no one could see. What a selection shows while it is made is now kept here and
 * drawn by the full interface's code; and a path still open closes into the selection when another
 * way of selecting is chosen, where that dropped it.
 */
class PocketSelectionTest {
    private val dir = "src/main/java/io/github/artcraftandroid/procraftpocket"
    private fun source(name: String) = File("$dir/$name").readText()

    /** A canvas whose selection tool behaves as the core's does (its select_finger_tests.rs), noting what is asked of it. */
    private class Canvas {
        val calls = mutableListOf<String>()
        var view = listOf(1f, 0f, 0f, 1f, 0f, 0f)
        var how: SelectTouch? = null
        var look: SelectionDisplay? = null
        var selected = false

        /** The open freehand path and the shapes joined, canvas pixels. */
        var path = emptyList<Float>()
        var outlines = emptyList<List<Float>>()
        var box = emptyList<Float>()
        var hover: Offset? = null

        private fun closePath() {
            if (path.size >= 6) {
                outlines = outlines + listOf(path)
                selected = true
            }
            path = emptyList()
        }

        private fun onScreen(p: List<Float>) = p.chunked(2).flatMap { (x, y) -> canvasToWindow(x, y, view).let { listOf(it.x, it.y) } }

        val session = Proxy.newProxyInstance(CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java)) { _, m, args ->
            calls += m.name
            when (m.name) {
                "setTouchSelecting" -> {
                    how = args[0] as SelectTouch?
                    // the core lets go of a path still open when the tool is told closed
                    if (how == null) path = emptyList()
                    null
                }
                "setSelectionDisplay" -> {
                    look = args[0] as SelectionDisplay
                    null
                }
                "hasSelection" -> selected
                "viewMatrix" -> view
                "freehandPath" -> onScreen(path)
                "selectionOutlines" -> outlines
                "takenPluginItemsBox" -> box
                "closeFreehand" -> {
                    closePath()
                    null
                }
                "closeSelectionTool" -> {
                    closePath()
                    outlines = emptyList()
                    true
                }
                "settleSelectionShapes" -> {
                    calls[calls.lastIndex] = "settle ${args[0]}"
                    outlines = emptyList()
                    true
                }
                "selectNone" -> {
                    selected = false
                    outlines = emptyList()
                    null
                }
                "setSelectHover" -> {
                    hover = if (args[2] as Boolean) Offset(args[0] as Float, args[1] as Float) else null
                    path.isNotEmpty()
                }
                "showColourSelection" -> {
                    calls[calls.lastIndex] = "show ${args[2]}"
                    null
                }
                else -> error(m.name)
            }
        } as CanvasSessionInterface
    }

    private val canvas = Canvas()
    private val frames = mutableListOf<() -> Unit>()
    private val kept = mutableListOf<Float>()
    private val tool = PocketSelecting(0.5f, { kept += it }, { frames += it })

    /** The next frame: what waits for it runs; how much did. */
    private fun frame(): Int {
        val due = frames.toList()
        frames.clear()
        due.forEach { it() }
        return due.size
    }

    private fun open() = tool.begin(canvas.session)

    private val lasso = listOf(10f, 10f, 90f, 10f, 90f, 60f)

    @Test
    fun theFreehandPathShowsAsItIsDrawnAndFollowsTheView() {
        open()
        assertEquals(SelectTouch(SelectKind.FREEHAND, SelectionJoin.ADD, 0.5f), canvas.how)
        assertFalse(tool.drawing)
        // the finger's moves: the path read once a frame, however many came
        canvas.path = lasso
        repeat(4) { tool.touched(TouchCommand.FreehandChanged) }
        assertEquals(emptyList<Offset>(), tool.marks().path)
        canvas.calls.clear()
        assertEquals(1, frame())
        assertEquals(1, canvas.calls.count { it == "freehandPath" })
        assertEquals(listOf(Offset(10f, 10f), Offset(90f, 10f), Offset(90f, 60f)), tool.marks().path)
        assertTrue(tool.drawing)
        // lifted, it stays open and shown
        tool.touchEnded()
        assertEquals(3, tool.marks().path.size)
        // pinched to 200% and moved: it lies where the canvas took it
        canvas.view = listOf(2f, 0f, 0f, 2f, 5f, -5f)
        tool.viewMoved()
        assertEquals(listOf(Offset(25f, 15f), Offset(185f, 15f), Offset(185f, 115f)), tool.marks().path)
        // read through a turned view it is the same path
        canvas.view = listOf(0f, 2f, -2f, 0f, 300f, 0f)
        tool.refresh()
        assertEquals(listOf(Offset(280f, 20f), Offset(280f, 180f), Offset(180f, 180f)), tool.marks().path)
        // two fingers tapped take a step back: read again
        canvas.path = lasso.take(4)
        tool.refresh()
        assertEquals(2, tool.marks().path.size)
    }

    @Test
    fun theDraggedShapeShowsUntilItIsLetGoOrTakenAway() {
        open()
        tool.choose(SelectKind.RECTANGLE)
        tool.touched(TouchCommand.SelectionDrag(10f, 20f, 60f, 5f))
        assertEquals(Offset(10f, 20f) to Offset(60f, 5f), tool.marks().drag)
        assertFalse(tool.marks().ellipse)
        tool.touched(TouchCommand.SelectionChanged)
        assertNull(tool.marks().drag)
        tool.choose(SelectKind.ELLIPSE)
        tool.touched(TouchCommand.SelectionDrag(10f, 20f, 60f, 5f))
        assertTrue(tool.marks().ellipse)
        // the system took the touch (the core says nothing of it): nothing stays on the canvas
        tool.touchEnded()
        assertNull(tool.marks().drag)
    }

    @Test
    fun theShapesJoinedAndTheStrokesTakenShowWhileTheToolIsOpen() {
        canvas.view = listOf(1f, 0f, 0f, 1f, 100f, 0f)
        open()
        canvas.outlines = listOf(lasso)
        canvas.box = listOf(0f, 0f, 10f, 0f, 10f, 10f, 0f, 10f)
        // nothing is selected: none of it
        tool.refresh()
        assertEquals(SelectionMarks(), tool.marks())
        canvas.selected = true
        tool.refresh()
        assertEquals(listOf(listOf(Offset(110f, 10f), Offset(190f, 10f), Offset(190f, 60f))), tool.marks().outlines)
        assertEquals(listOf(Offset(100f, 0f), Offset(110f, 0f), Offset(110f, 10f), Offset(100f, 10f)), tool.marks().taken)
        tool.end()
        assertFalse(tool.open)
        assertEquals(SelectionMarks(), tool.marks())
    }

    @Test
    fun automaticsThresholdShowsAsItIsSlidAndIsKept() {
        open()
        tool.choose(SelectKind.AUTOMATIC)
        canvas.calls.clear()
        tool.touched(TouchCommand.SelectionThreshold(30f, 40f, 0.55f, false))
        tool.touched(TouchCommand.SelectionThreshold(30f, 40f, 0.6f, false))
        // what it would select shown once a frame, at the newest threshold
        assertEquals(1, frame())
        assertEquals(listOf("show 0.6"), canvas.calls.filter { it.startsWith("show") })
        assertEquals(Offset(30f, 40f) to 0.6f, tool.sliding)
        assertEquals(Offset(30f, 40f), tool.marks().picked)
        // let go before the frame came: the core made the selection, nothing is shown over it
        tool.touched(TouchCommand.SelectionThreshold(30f, 40f, 0.7f, false))
        tool.touched(TouchCommand.SelectionThreshold(30f, 40f, 0.72f, true))
        tool.touched(TouchCommand.SelectionChanged)
        frame()
        assertEquals(1, canvas.calls.count { it.startsWith("show") })
        assertNull(tool.sliding)
        assertNull(tool.marks().picked)
        // the next one starts there, in this canvas and the next
        assertEquals(listOf(0.72f), kept)
        tool.refresh()
        assertEquals(SelectTouch(SelectKind.AUTOMATIC, SelectionJoin.ADD, 0.72f), canvas.how)
    }

    @Test
    fun selectingByColourTintsAndTheOtherWaysLayBands() {
        open()
        assertEquals(SelectionDisplay.STRIPES, canvas.look)
        tool.choose(SelectKind.AUTOMATIC)
        assertEquals(SelectionDisplay.TINT, canvas.look)
        tool.choose(SelectKind.RECTANGLE)
        assertEquals(SelectionDisplay.STRIPES, canvas.look)
        tool.choose(SelectKind.AUTOMATIC)
        tool.end()
        assertEquals(SelectionDisplay.STRIPES, canvas.look)
    }

    @Test
    fun theMarkShowsUnderAHoveringPen() {
        tool.hovers(Offset(5f, 6f))
        assertNull("the tool is closed", tool.marks().hover)
        open()
        tool.hovers(Offset(5f, 6f))
        assertEquals(Offset(5f, 6f), tool.marks().hover)
        assertEquals(Offset(5f, 6f), canvas.hover)
        assertEquals("no path to pull", 0, frame())
        // an open path's next side is pulled to it
        canvas.path = lasso
        tool.hovers(Offset(7f, 8f))
        assertEquals(1, frame())
        assertEquals(3, tool.marks().path.size)
        tool.hovers(null)
        assertNull(tool.marks().hover)
        assertNull(canvas.hover)
    }

    @Test
    fun leavingWithAPathOpenClosesItIntoTheSelection() {
        open()
        canvas.path = lasso
        canvas.calls.clear()
        tool.end()
        assertTrue("the lasso was lost", canvas.selected)
        assertTrue(canvas.calls.indexOf("closeSelectionTool") in 0 until canvas.calls.indexOf("setTouchSelecting"))
        assertNull(canvas.how)
        // opened again: Freehand, adding
        tool.begin(canvas.session)
        assertEquals(SelectTouch(SelectKind.FREEHAND, SelectionJoin.ADD, 0.5f), canvas.how)
    }

    @Test
    fun anotherWayChosenWithAPathOpenClosesItFirst() {
        open()
        canvas.path = lasso
        canvas.calls.clear()
        tool.choose(SelectKind.RECTANGLE)
        assertTrue("the lasso was lost", canvas.selected)
        assertEquals(SelectTouch(SelectKind.RECTANGLE, SelectionJoin.ADD, 0.5f), canvas.how)
        assertTrue("settle ADD" in canvas.calls)
        // the way chosen already does nothing
        canvas.calls.clear()
        tool.choose(SelectKind.RECTANGLE)
        assertEquals(emptyList<String>(), canvas.calls)
    }

    @Test
    fun removeTakesFromWhatIsSelectedAndNeverLosesAnOpenPath() {
        open()
        // nothing selected yet: the path stays open, and what closes it adds
        canvas.path = lasso
        tool.chooseJoin(remove = true)
        assertTrue(tool.removes)
        assertEquals(lasso, canvas.path)
        assertEquals(SelectionJoin.ADD, canvas.how?.join)
        // closed (a tap on its dot), what comes next takes away
        canvas.path = emptyList()
        canvas.selected = true
        tool.refresh()
        assertEquals(SelectionJoin.REMOVE, canvas.how?.join)
        // the next path open, the selection gone (undone): told to add again, the path kept
        canvas.path = lasso
        canvas.selected = false
        tool.refresh()
        assertEquals(SelectionJoin.ADD, canvas.how?.join)
        assertEquals(lasso, canvas.path)
        // with one there, the shapes waiting join as chosen
        canvas.selected = true
        canvas.calls.clear()
        tool.chooseJoin(remove = false)
        assertTrue("settle ADD" in canvas.calls)
        assertFalse(tool.removes)
    }

    @Test
    fun clearLetsAnOpenPathGo() {
        open()
        canvas.path = lasso
        tool.refresh()
        assertTrue(tool.drawing)
        tool.clear()
        assertFalse(tool.drawing)
        assertFalse(canvas.selected)
        assertEquals(SelectionMarks(), tool.marks())
        // and the button takes it, greyed as before with neither
        assertTrue(source("PocketTools.kt").contains("tool(PcIcons.ClearSelection, selected || selecting.drawing) { selecting.clear(); vm.changed() }"))
    }

    @Test
    fun aPointGoesBackThroughTheViewItCameBy() {
        val m = listOf(0f, 2f, -2f, 0f, 300f, 10f)
        val p = canvasToWindow(12f, 34f, m)
        val back = windowToCanvas(p, m)!!
        assertEquals(12f, back.x, 0.001f)
        assertEquals(34f, back.y, 0.001f)
        assertNull(windowToCanvas(p, listOf(0f, 0f, 0f, 0f, 1f, 1f)))
        assertNull(windowToCanvas(p, emptyList()))
    }

    @Test
    fun aMoveThatOnlyDrawsTheMarksReadsNothingElse() {
        assertTrue(movesOnlyMarks(TouchCommand.FreehandChanged))
        assertTrue(movesOnlyMarks(TouchCommand.SelectionDrag(0f, 0f, 1f, 1f)))
        assertTrue(movesOnlyMarks(TouchCommand.SelectionThreshold(0f, 0f, 0.5f, false)))
        assertFalse(movesOnlyMarks(TouchCommand.SelectionThreshold(0f, 0f, 0.5f, true)))
        assertFalse(movesOnlyMarks(TouchCommand.SelectionChanged))
        assertFalse(movesOnlyMarks(TouchCommand.Undo))
    }

    @Test
    fun theCanvasHandsTheSelectionItsTouches() {
        val view = source("PocketCanvasView.kt")
        val obey = view.substringAfter("private fun obey(").substringBefore("\n    }\n")
        val line = obey.lines().single { it.contains("-> onSelect(c)") }
        for (c in listOf("SelectionDrag", "SelectionThreshold", "FreehandChanged", "SelectionChanged")) assertTrue(c, line.contains("TouchCommand.$c"))
        assertTrue(obey.contains("if (out.any { !movesOnlyMarks(it) }) onChanged()"))
        assertTrue(view.contains("onHover(if (over) Offset(e.x, e.y) else null)"))
        val screen = source("PocketCanvasScreen.kt")
        for (wired in listOf(
            "v.onSelect = { vm.selecting.touched(it) }", "v.onTouchEnded = { vm.selecting.touchEnded() }", "v.onHover = { vm.selecting.hovers(it) }",
            "SelectionOverlay(vm.selecting)", "MessageCapsule(AnnotatedString(selectionThresholdText(slid.second)), modifier)",
            // quick taps make a path's points: no QuickMenu in their place
            "v.quickMenuOn = { vm.quickMenu && !vm.selecting.open }",
        )) assertTrue(wired, screen.contains(wired))
        // the marks over the canvas, under the panels
        assertTrue(screen.indexOf("SelectionOverlay(vm.selecting)") < screen.indexOf("if (panel != null) PocketPanel(vm, panel)"))
        val vm = source("PocketViewModel.kt")
        assertTrue(vm.substringAfter("fun changed(lapse: Boolean = true) {").substringBefore("\n    }\n").contains("selecting.refresh()"))
        assertTrue(vm.substringAfter("fun refreshView() {").substringBefore("\n    }\n").contains("selecting.viewMoved()"))
        val sheet = source("PocketTools.kt").substringAfter("fun SelectionSheet(").substringBefore("\n}\n")
        assertTrue(sheet.contains("selecting.begin(session)\n        onDispose { selecting.end() }"))
        // told to the core only there
        assertFalse(sheet.contains("setTouchSelecting"))
    }
}
