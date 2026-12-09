package io.github.artcraftandroid.procraftpocket

import android.annotation.SuppressLint
import android.content.Context
import android.os.SystemClock
import android.util.Log
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import io.github.artcraftandroid.procraft.canvas.NativeWindows
import io.github.artcraftandroid.procraft.canvas.palmContact
import io.github.artcraftandroid.procraft.canvas.penLean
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

    /** A touch changed what the interface reads (a stroke, a gesture's command). */
    var onChanged: () -> Unit = {}

    /** Three fingers swiped down: the Copy & Paste panel opens. */
    var onCopyPaste: () -> Unit = {}

    /** After every touch (and a crop's frame moved by the touches' timers). */
    var onTouched: () -> Unit = {}

    /** The view moved (a gesture, the window), or will move into place for a while; the guide's handles were worked. */
    var onViewMoved: () -> Unit = {}
    var onViewSettles: () -> Unit = {}
    var onGuide: () -> Unit = {}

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
        obey(session.touchTick(SystemClock.uptimeMillis().toDouble()))
        scheduleTouchTick()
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

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(e: MotionEvent): Boolean {
        val s = session
        val out = when (e.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                val i = e.actionIndex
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
        // a stroke or gesture ended: layers, history and the like read again
        if (e.actionMasked == MotionEvent.ACTION_UP || e.actionMasked == MotionEvent.ACTION_CANCEL) onChanged()
        scheduleTouchTick()
        return true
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
                    else -> onStep(session.undo(), "Undo")
                }
                TouchCommand.Redo -> onStep(session.redo(), "Redo")
                TouchCommand.CopyPaste -> onCopyPaste()
                is TouchCommand.Pick -> onPick(c.x, c.y)
                TouchCommand.PickDone -> onPickEnd(true)
                TouchCommand.PickCancel -> onPickEnd(false)
                TouchCommand.CropChanged -> onTouched()
                TouchCommand.ViewMoved -> onViewMoved()
                TouchCommand.ViewSettles -> onViewSettles()
                TouchCommand.GuideTouched, TouchCommand.GuideChanged -> onGuide()
                is TouchCommand.TransformMoved -> onTransformMoved(c.transform)
                is TouchCommand.TransformHeld -> onTransformHeld(c.handle, c.x, c.y)
                is TouchCommand.TransformLetGo -> onTransformLetGo(c.handle, c.x, c.y)
                TouchCommand.CursorGone -> onTransformHeld(null, 0f, 0f)
                else -> Unit
            }
        }
        if (out.isNotEmpty()) onChanged()
    }

    private fun scheduleTouchTick() {
        removeCallbacks(touchTick)
        val due = session.touchDeadline() ?: return
        postDelayed(touchTick, (due - SystemClock.uptimeMillis()).toLong().coerceAtLeast(0L))
    }

    private fun samples(e: MotionEvent, i: Int): List<PenSample> {
        val out = ArrayList<PenSample>(e.historySize + 1)
        for (h in 0 until e.historySize) {
            out += PenSample(
                e.getHistoricalX(i, h),
                e.getHistoricalY(i, h),
                e.getHistoricalPressure(i, h),
                penLean(e.getHistoricalAxisValue(MotionEvent.AXIS_TILT, i, h), e.getHistoricalOrientation(i, h)),
                e.getHistoricalOrientation(i, h),
                e.getHistoricalEventTime(h).toDouble(),
            )
        }
        out += PenSample(e.getX(i), e.getY(i), e.getPressure(i), penLean(e.getAxisValue(MotionEvent.AXIS_TILT, i), e.getOrientation(i)), e.getOrientation(i), e.eventTime.toDouble())
        return out
    }

    private companion object {
        const val TAG = "ProCraftPocket"
    }
}
