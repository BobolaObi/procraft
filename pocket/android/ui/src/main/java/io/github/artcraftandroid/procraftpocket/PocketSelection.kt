package io.github.artcraftandroid.procraftpocket

import android.view.Choreographer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import io.github.artcraftandroid.procraft.core.CanvasSessionInterface
import io.github.artcraftandroid.procraft.core.SelectKind
import io.github.artcraftandroid.procraft.core.SelectTouch
import io.github.artcraftandroid.procraft.core.SelectionDisplay
import io.github.artcraftandroid.procraft.core.SelectionJoin
import io.github.artcraftandroid.procraft.core.TouchCommand
import io.github.artcraftandroid.procraft.ui.SelectionMarks
import io.github.artcraftandroid.procraft.ui.SelectionMarksOver
import kotlin.math.abs

/** Window point [p] back through the view [m] (`[a, b, c, d, e, f]`), in canvas pixels; none where the view can't be turned back. */
fun windowToCanvas(p: Offset, m: List<Float>): Offset? {
    if (m.size < 6) return null
    val det = m[0] * m[3] - m[1] * m[2]
    if (abs(det) < 1e-9f) return null
    val x = p.x - m[4]
    val y = p.y - m[5]
    return Offset((m[3] * x - m[2] * y) / det, (m[0] * y - m[1] * x) / det)
}

/** Points kept x then y, one after the other. */
private fun pointsOf(flat: List<Float>): List<Offset> = List(flat.size / 2) { Offset(flat[2 * it], flat[2 * it + 1]) }

/**
 * Whether [c] only moves what shows over the canvas while a selection is made: neither the artwork
 * nor what the interface reads from it changed.
 */
fun movesOnlyMarks(c: TouchCommand): Boolean =
    c is TouchCommand.SelectionDrag || c == TouchCommand.FreehandChanged || (c is TouchCommand.SelectionThreshold && !c.done)

/**
 * The Selection tool while its sheet is open ([begin] to [end]): how the canvas's touches select,
 * told to the core, and what shows over the canvas while a selection is made ([marks]), as the
 * touches tell it ([touched]). A colour selection starts at [threshold], kept for the next
 * ([keepThreshold]); [nextFrame] runs its block at the next frame, as many moves come in one.
 */
class PocketSelecting(
    private var threshold: Float = 0.5f,
    private val keepThreshold: (Float) -> Unit = {},
    private val nextFrame: (() -> Unit) -> Unit = { run -> Choreographer.getInstance().postFrameCallback { run() } },
) {
    private var session: CanvasSessionInterface? = null

    /** How the touches were last told to select. */
    private var told: SelectTouch? = null

    var open by mutableStateOf(false)
        private set

    /** The way of selecting chosen: Freehand each time the tool opens. */
    var kind by mutableStateOf(SelectKind.FREEHAND)
        private set

    /** Remove is chosen: shapes take away from the selection there is (with none yet they add). */
    var removes by mutableStateOf(false)
        private set

    /** A colour selection's threshold being slid: where its colour is picked (window pixels), and the threshold (0..1). */
    var sliding by mutableStateOf<Pair<Offset, Float>?>(null)
        private set

    // in window pixels: the shape being dragged out, where a pen or a pointer hovers
    private var drag by mutableStateOf<Pair<Offset, Offset>?>(null)
    private var hover by mutableStateOf<Offset?>(null)

    // in canvas pixels, shown through the view: the freehand path, the shapes joined, the strokes' box
    private var path by mutableStateOf<List<Offset>>(emptyList())
    private var outlines by mutableStateOf<List<List<Offset>>>(emptyList())
    private var taken by mutableStateOf<List<Offset>>(emptyList())
    private var view by mutableStateOf<List<Float>>(emptyList())

    private var pathDue = false
    private var slideDue: Pair<Offset, Float>? = null

    /** A freehand path is open (drawn or tapped out, not closed yet). */
    val drawing by derivedStateOf { path.isNotEmpty() }

    /** The tool opens on [s]: Freehand, adding. */
    fun begin(s: CanvasSessionInterface) {
        session = s
        open = true
        look(s)
        refresh()
    }

    /** The tool closes: a path still open closes into the selection first, then the touches paint again. */
    fun end() {
        val s = session ?: return
        s.closeSelectionTool(false)
        s.setTouchSelecting(null)
        session = null
        told = null
        open = false
        kind = SelectKind.FREEHAND
        removes = false
        look(s)
        touchEnded()
        hover = null
        path = emptyList()
        outlines = emptyList()
        taken = emptyList()
    }

    /** Another way of selecting: a path still open closes first, and the shapes joined are settled. */
    fun choose(k: SelectKind) {
        val s = session ?: return
        if (k == kind) return
        settle(s, joinOf(s))
        kind = k
        look(s)
        refresh()
    }

    /** Add, or Remove ([remove]): what comes next joins so, and so do the shapes not yet settled (with nothing selected yet, only what comes next). */
    fun chooseJoin(remove: Boolean) {
        val s = session ?: return
        removes = remove
        if (s.hasSelection()) settle(s, joinOf(s))
        refresh()
    }

    /** Clear: the path still open and the selection go. */
    fun clear() {
        val s = session ?: return
        s.closeFreehand()
        s.selectNone()
        refresh()
    }

    private fun settle(s: CanvasSessionInterface, join: SelectionJoin) {
        s.closeFreehand()
        s.settleSelectionShapes(join)
    }

    private fun joinOf(s: CanvasSessionInterface) = if (removes && s.hasSelection()) SelectionJoin.REMOVE else SelectionJoin.ADD

    /** Selecting by colour tints what is selected; the other ways lay bands over the rest. */
    private fun look(s: CanvasSessionInterface) =
        s.setSelectionDisplay(if (open && kind == SelectKind.AUTOMATIC) SelectionDisplay.TINT else SelectionDisplay.STRIPES)

    /** The selection tool's touch on the canvas, as the core tells it. */
    fun touched(c: TouchCommand) {
        if (session == null) return
        when (c) {
            is TouchCommand.SelectionDrag -> drag = Offset(c.x0, c.y0) to Offset(c.x1, c.y1)
            is TouchCommand.SelectionThreshold -> slid(Offset(c.x, c.y), c.threshold, c.done)
            TouchCommand.FreehandChanged -> pathChanged()
            // (what is selected is read again with the rest the canvas changed: [refresh])
            TouchCommand.SelectionChanged -> touchEnded()
            else -> Unit
        }
    }

    /** The last finger or pen lifted, or the system took the touch: no shape is dragged and no threshold slid any more. */
    fun touchEnded() {
        drag = null
        slideDue = null
        sliding = null
    }

    /** A colour selection's threshold slid from [p]: what it would select is shown, once a frame; [done], it is kept for the next. */
    private fun slid(p: Offset, t: Float, done: Boolean) {
        if (done) {
            slideDue = null
            sliding = null
            threshold = t
            keepThreshold(t)
            return
        }
        val waiting = slideDue != null
        slideDue = p to t
        if (waiting) return
        nextFrame {
            slideDue?.let { (at, now) ->
                slideDue = null
                sliding = at to now
                session?.showColourSelection(at.x, at.y, now)
            }
        }
    }

    /** The freehand path is read at the next frame: a pen sends many moves a frame, each a longer path. */
    private fun pathChanged() {
        if (pathDue) return
        pathDue = true
        nextFrame {
            pathDue = false
            session?.let(::readPath)
        }
    }

    private fun readPath(s: CanvasSessionInterface) {
        val m = s.viewMatrix()
        view = m
        path = pointsOf(s.freehandPath()).mapNotNull { windowToCanvas(it, m) }
    }

    /** The canvas may have changed (a selection made, a step undone): what shows is read again, and the touches told how they now join. */
    fun refresh() {
        val s = session ?: return
        val has = s.hasSelection()
        readPath(s)
        outlines = if (has) s.selectionOutlines().map(::pointsOf) else emptyList()
        taken = if (has) pointsOf(s.takenPluginItemsBox()) else emptyList()
        val how = SelectTouch(kind, joinOf(s), threshold)
        if (how != told) {
            // (never told closed in between: that would drop a path still open)
            told = how
            s.setTouchSelecting(how)
        }
    }

    /** The view moved: what lies on the canvas goes with it. */
    fun viewMoved() {
        view = session?.viewMatrix() ?: return
    }

    /** A pen or a pointer hovers at [at] (window pixels; none: gone): the tool's mark shows there, an open path's next side pulled to it. */
    fun hovers(at: Offset?) {
        val s = session ?: return
        hover = at
        if (s.setSelectHover(at?.x ?: 0f, at?.y ?: 0f, at != null)) pathChanged()
    }

    /** What shows over the canvas now. */
    internal fun marks(): SelectionMarks {
        val m = view
        fun shown(p: List<Offset>) = if (m.size < 6) emptyList() else p.map { canvasToWindow(it.x, it.y, m) }
        return SelectionMarks(
            path = shown(path),
            drag = drag,
            ellipse = kind == SelectKind.ELLIPSE,
            outlines = outlines.map(::shown),
            taken = shown(taken),
            picked = sliding?.first,
            hover = hover,
        )
    }
}

/**
 * What shows over the canvas while the Selection tool is open, drawn as the full interface draws
 * it: the freehand path and the dot that closes it, the shape being dragged out, the paths of the
 * shapes joined, the cross where a colour is picked and the mark under a hovering pen.
 */
@Composable
fun SelectionOverlay(selecting: PocketSelecting) {
    if (selecting.open) SelectionMarksOver { selecting.marks() }
}
