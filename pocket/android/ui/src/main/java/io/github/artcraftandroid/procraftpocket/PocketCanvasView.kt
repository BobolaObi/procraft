package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.core.CanvasSessionInterface
import io.github.artcraftandroid.procraft.tr
import android.annotation.SuppressLint
import android.content.Context
import android.os.SystemClock
import android.util.Log
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import androidx.compose.ui.geometry.Offset
import io.github.artcraftandroid.procraft.canvas.NativeWindows
import io.github.artcraftandroid.procraft.canvas.JoinedTouch
import io.github.artcraftandroid.procraft.canvas.palmContact
import io.github.artcraftandroid.procraft.canvas.penSamples
import io.github.artcraftandroid.procraft.canvas.pointerKindOf
import io.github.artcraftandroid.procraft.canvas.tiltKnown
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.MobileException
import io.github.artcraftandroid.procraft.core.PenSample
import io.github.artcraftandroid.procraft.core.PointerKind
import io.github.artcraftandroid.procraft.core.TouchCommand
import io.github.artcraftandroid.procraft.core.TouchMove
import io.github.artcraftandroid.procraft.core.TransformAction
import io.github.artcraftandroid.procraft.core.TransformBox
import io.github.artcraftandroid.procraft.core.TransformHandle

/**
 * The canvas: [session] drawn into this view's surface, and every pen and finger touch handed to
 * the core's shared touches (painting, the gestures), with the few answers Pocket acts on so far.
 */
@SuppressLint("ViewConstructor")
class PocketCanvasView(context: Context, private val session: CanvasSession) : SurfaceView(context), SurfaceHolder.Callback {
    /** An undo or redo the touches did (what it undid or redid, and which): the message bar tells it. */
    var onStep: (String?, String) -> Unit = { _, _ -> }

    /** A plain undo the touches asked for: a finished text's step goes back to editing it first. */
    var onUndo: () -> Unit = { onStep(session.undo(), tr("Undo")) }

    /** A touch changed what the interface reads (a stroke, a gesture's command). */
    var onChanged: () -> Unit = {}

    /** The canvas is shown for the first time (its window attached). */
    var onShown: () -> Unit = {}

    /** Whether a finger or pen is on the canvas: a stroke under way (or a gesture). */
    var touching = false
        private set

    /** Three fingers swiped down: the Copy & Paste panel opens. */
    var onCopyPaste: () -> Unit = {}

    /** Paint, Smudge or Erase touched a text layer (which takes none until rasterized). */
    var onTextLayer: () -> Unit = {}

    /** After every touch (and a crop's frame moved by the touches' timers). */
    var onTouched: () -> Unit = {}

    /** A finger or pen went down: the strokes' sound (a plugin's) wakes if it rests. */
    var onDown: () -> Unit = {}

    /** Whether a hovering pen tells the canvas where it is: while a plugin makes the strokes' sound (a spray can rattles shaken above it). */
    var hoverHeard: () -> Boolean = { false }

    /** Whether QuickMenu is on: a finger's second quick tap then opens it ([onDoubleTap]) and paints nothing. */
    var quickMenuOn: () -> Boolean = { false }
    var onDoubleTap: () -> Unit = {}

    /** The selection tool's touch: a shape dragged out, a colour's threshold slid, the freehand path drawn, a selection made. */
    var onSelect: (TouchCommand) -> Unit = {}

    /** The last finger or pen lifted, or the system took the touch. */
    var onTouchEnded: () -> Unit = {}

    /** A pen or a pointer hovers over the canvas (window pixels), or no more (none). */
    var onHover: (Offset?) -> Unit = {}

    /** The touch under way, for a finger's double tap: where and when it went down, whether it moved or was joined. */
    private val taps = DoubleTaps()

    /** One finger at window pixel (x, y), its stroke's newest stamp [radius] across on the screen (none: not painting, or let go). */
    var onCursor: (Float, Float, Float?) -> Unit = { _, _, _ -> }

    /** The view moved (a gesture, the window), or will move into place for a while; the guide's handles were worked. */
    var onViewMoved: () -> Unit = {}
    var onViewSettles: () -> Unit = {}
    var onGuide: () -> Unit = {}

    /** A tap on a guide handle: a perspective guide's point (its place), or the centre of the others (null), at window pixel (x, y). */
    var onGuideNode: (Int?, Float, Float) -> Unit = { _, _, _ -> }

    /** A held finger's eyedropper: under window pixel (x, y), then let go (true: its colour taken) or called off. */
    var onPick: (Float, Float) -> Unit = { _, _ -> }
    var onPickEnd: (Boolean) -> Unit = {}

    /**
     * A transform's touch: the box as it now is (none: as it was); the node held at window pixel
     * (x, y) (none: nothing held, the pointer went), and the node let go of there.
     */
    var onTransformMoved: (TransformBox?) -> Unit = {}
    var onTransformHeld: (TransformHandle?, Float, Float) -> Unit = { _, _, _ -> }
    var onTransformLetGo: (TransformHandle, Float, Float) -> Unit = { _, _, _ -> }

    /** Whether a transform is open (an undo then takes back its own last change). */
    var transforming: () -> Boolean = { false }

    private var attached = false
    private var fitted = false

    /** Pointers the screen took for palms: the shared touches never see them. */
    private val palms = mutableSetOf<Int>()

    private val touchTick = Runnable {
        guardTouch(session) {
            obey(session.touchTick(SystemClock.uptimeMillis().toDouble()))
            scheduleTouchTick()
        }
    }

    init {
        holder.addCallback(this)
    }

    override fun surfaceCreated(holder: SurfaceHolder) = Unit

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        if (attached) {
            session.resizeWindow(width.toUInt(), height.toUInt())
            onViewMoved()
            return
        }
        val id = NativeWindows.acquire(holder.surface)
        if (id == 0L) {
            Log.e(TAG, "no native window for the surface")
            return
        }
        try {
            session.attachWindow(id.toULong(), width.toUInt(), height.toUInt())
            session.setDisplayScale(resources.displayMetrics.density)
            attached = true
            if (!fitted) {
                session.fitView()
                fitted = true
                onShown()
            }
            onViewMoved()
        } catch (e: MobileException) {
            NativeWindows.release(id)
            Log.e(TAG, "attaching the window", e)
        }
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        detach()
    }

    /** Lets the session's window go for good (the view is leaving). */
    fun finish() {
        removeCallbacks(touchTick)
        detach()
    }

    private fun detach() {
        // returns once the render thread has stopped drawing into the surface
        if (attached) session.detachWindow()
        attached = false
    }

    /** The brush cursor follows one finger painting: where its stroke goes, as big as its newest stamp. */
    private fun showCursor(e: MotionEvent) {
        val ended = e.actionMasked == MotionEvent.ACTION_UP || e.actionMasked == MotionEvent.ACTION_CANCEL
        if (ended || e.pointerCount != 1) {
            onCursor(0f, 0f, null)
            return
        }
        val at = session.cursorPoint(e.x, e.y).takeIf { it.size == 2 }
        onCursor(at?.get(0) ?: e.x, at?.get(1) ?: e.y, session.cursorRadius())
    }

    /** Tells the canvas's fingers from those on the interface over it (a thumb on a slider while a finger paints). */
    private val joined = JoinedTouch()

    /** A pointer landed, [here] on the canvas or on the interface over it: told before the touch comes. */
    fun landed(e: MotionEvent, here: Boolean) {
        if (e.actionMasked == MotionEvent.ACTION_POINTER_DOWN) joined.landed(e.getPointerId(e.actionIndex), here)
    }

    override fun dispatchTouchEvent(e: MotionEvent): Boolean = joined.own(e) { super.dispatchTouchEvent(it) }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(e: MotionEvent): Boolean {
        guardTouch(session) { touchEvent(e) }
        return true
    }

    private fun touchEvent(e: MotionEvent) {
        val s = session
        touching = e.actionMasked != MotionEvent.ACTION_UP && e.actionMasked != MotionEvent.ACTION_CANCEL
        val slop = android.view.ViewConfiguration.get(context).scaledTouchSlop.toFloat()
        val quick = quickMenuOn() && taps.track(e, pointerKindOf(e, e.actionIndex) == PointerKind.FINGER, slop, android.view.ViewConfiguration.get(context).scaledDoubleTapSlop.toFloat())
        val out = when (e.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                val i = e.actionIndex
                onDown()
                if (e.actionMasked == MotionEvent.ACTION_DOWN) palms.clear()
                // what the shared touches still hold of a pointer no longer down lost its lift
                val lost = s.touchPointers((0 until e.pointerCount).map { e.getPointerId(it).toULong() })
                val kind = pointerKindOf(e, i)
                lost + if (isPalm(e, i, kind)) {
                    palms += e.getPointerId(i)
                    emptyList()
                } else {
                    if (kind == PointerKind.STYLUS || kind == PointerKind.STYLUS_ERASER) s.setPenTiltKnown(tiltKnown(e))
                    s.touchDown(e.getPointerId(i).toULong(), kind, samples(e, i))
                }
            }
            MotionEvent.ACTION_MOVE -> {
                val grown = (0 until e.pointerCount).filter { i -> e.getPointerId(i) !in palms && isPalm(e, i, pointerKindOf(e, i)) }
                val back = grown.flatMap { i ->
                    palms += e.getPointerId(i)
                    s.touchCancelOne(e.getPointerId(i).toULong())
                }
                back + s.touchMoves(
                    (0 until e.pointerCount).filter { i -> e.getPointerId(i) !in palms }.map { i -> TouchMove(e.getPointerId(i).toULong(), samples(e, i)) },
                )
            }
            MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_UP -> {
                val i = e.actionIndex
                when {
                    palms.remove(e.getPointerId(i)) -> emptyList()
                    // the system took the pointer back: what it did is undone, not ended
                    e.flags and MotionEvent.FLAG_CANCELED != 0 -> s.touchCancelOne(e.getPointerId(i).toULong())
                    // a finger's second quick tap: QuickMenu opens, and the tap paints nothing
                    quick -> s.touchCancelOne(e.getPointerId(i).toULong()).also { post { onDoubleTap() } }
                    else -> s.touchUp(e.getPointerId(i).toULong(), samples(e, i))
                }
            }
            MotionEvent.ACTION_CANCEL -> {
                palms.clear()
                s.touchCancel()
            }
            else -> emptyList()
        }
        obey(out)
        onTouched()
        showCursor(e)
        // a stroke or gesture ended: layers, history and the like read again
        if (e.actionMasked == MotionEvent.ACTION_UP || e.actionMasked == MotionEvent.ACTION_CANCEL) {
            onTouchEnded()
            onChanged()
        }
        scheduleTouchTick()
    }

    override fun onHoverEvent(e: MotionEvent): Boolean {
        val over = e.actionMasked == MotionEvent.ACTION_HOVER_ENTER || e.actionMasked == MotionEvent.ACTION_HOVER_MOVE
        if (over && hoverHeard()) session.soundHover(e.x, e.y)
        onHover(if (over) Offset(e.x, e.y) else null)
        return super.onHoverEvent(e)
    }

    private fun isPalm(e: MotionEvent, i: Int, kind: PointerKind): Boolean =
        palmContact(e.getToolType(i), kind, e.getTouchMajor(i), resources.displayMetrics.xdpi)

    /** Does what the shared touches asked, of what Pocket has so far. */
    private fun obey(out: List<TouchCommand>) {
        for (c in out) {
            when (c) {
                // with an adjustment open, its own changes go back first
                TouchCommand.Undo -> when {
                    session.adjustmentShown().adjustment != null -> session.adjustmentUndo()
                    // transforming, its own last change goes back (the box with it)
                    transforming() -> onTransformMoved(session.transformApply(TransformAction.UNDO))
                    else -> onUndo()
                }
                TouchCommand.Redo -> onStep(session.redo(), tr("Redo"))
                TouchCommand.CopyPaste -> onCopyPaste()
                TouchCommand.TextLayer -> onTextLayer()
                // a stroke or tap on a text layer lifted (asked as it lifts, the touch's text not yet edited here)
                is TouchCommand.TextTouched -> onTextLayer()
                is TouchCommand.Pick -> onPick(c.x, c.y)
                TouchCommand.PickDone -> onPickEnd(true)
                TouchCommand.PickCancel -> onPickEnd(false)
                TouchCommand.CropChanged -> onTouched()
                TouchCommand.ViewMoved -> onViewMoved()
                TouchCommand.ViewSettles -> onViewSettles()
                TouchCommand.GuideTouched, TouchCommand.GuideChanged -> onGuide()
                is TouchCommand.GuideNodeTapped -> onGuideNode(c.point?.toInt(), c.x, c.y)
                is TouchCommand.TransformMoved -> onTransformMoved(c.transform)
                is TouchCommand.TransformHeld -> onTransformHeld(c.handle, c.x, c.y)
                is TouchCommand.TransformLetGo -> onTransformLetGo(c.handle, c.x, c.y)
                TouchCommand.CursorGone -> onTransformHeld(null, 0f, 0f)
                is TouchCommand.SelectionDrag, is TouchCommand.SelectionThreshold, TouchCommand.FreehandChanged, TouchCommand.SelectionChanged -> onSelect(c)
                else -> Unit
            }
        }
        if (out.any { !movesOnlyMarks(it) }) onChanged()
    }

    private fun scheduleTouchTick() {
        removeCallbacks(touchTick)
        val due = session.touchDeadline() ?: return
        postDelayed(touchTick, (due - SystemClock.uptimeMillis()).toLong().coerceAtLeast(0L))
    }

    private fun samples(e: MotionEvent, i: Int): List<PenSample> = penSamples(e, i)

    private companion object {
        const val TAG = "ProCraftPocket"
    }
}

/**
 * Does [touch] to [session]; one that fails (in the core or here) is let go with the rest of its touches, the reason
 * in the log, rather than ending the app.
 */
internal fun guardTouch(session: CanvasSessionInterface, touch: () -> Unit) {
    try {
        touch()
    } catch (fault: Exception) {
        Log.e("ProCraftPocket", "a touch failed; its touches let go", fault)
        runCatching { session.touchCancel() }
    }
}
