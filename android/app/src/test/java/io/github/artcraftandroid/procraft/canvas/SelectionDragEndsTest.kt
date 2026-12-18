package io.github.artcraftandroid.procraft.canvas

import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * A rectangle or ellipse selection being dragged out whose touch the system takes back (its
 * gesture, the app going away) makes nothing, and the shared touches say nothing of it: its dashed
 * outline stayed on the canvas until the next selection. The touch's end clears it, lifted or taken
 * back, as the phone interface's canvas does.
 */
class SelectionDragEndsTest {
    private fun source(name: String) = File("src/main/java/io/github/artcraftandroid/procraft/canvas/$name").readText()

    @Test
    fun aShapeDraggedOutGoesWhenTheTouchEnds() {
        val model = source("CanvasViewModel.kt")
        val ended = model.substringAfter("fun selectTouchEnded()").substringBefore("\n    }")
        assertTrue(ended, ended.contains("shapeDrag = null"))
        val view = source("CanvasSurfaceView.kt")
        // every event's commands obeyed, then the touch's end (lifted, or taken back by the system)
        val route = view.substringAfter("private fun route(").substringBefore("\n    }\n")
        val after = route.substringAfter("obey(out)")
        assertTrue(after, after.contains("if (e.actionMasked == MotionEvent.ACTION_UP || e.actionMasked == MotionEvent.ACTION_CANCEL) vm.selectTouchEnded()"))
        // and the touches let go with the canvas no longer shown
        val letGo = view.substringAfter("private fun letGoTouches()").substringBefore("\n    }\n")
        assertTrue(letGo, letGo.contains("vm.selectTouchEnded()"))
    }
}
