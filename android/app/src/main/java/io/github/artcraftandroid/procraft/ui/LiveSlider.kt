package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import kotlin.math.roundToInt
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.conflate

/** A slider's row as a finger took it: where it is in the window (pixels), and its density. */
internal class HeldRow(val bounds: Rect, val density: Density) {
    /** How far along its track (0 to 1) a finger at [x] in the window is, wherever the row has gone since. */
    fun along(x: Float): Float {
        val inset = with(density) { SlideInset.toPx() }
        return ((x - bounds.left - inset) / (bounds.width - 2f * inset)).coerceIn(0f, 1f)
    }
}

/** A step that took longer than this to show is followed by as long a rest, so fewer are taken rather than more queued. */
private const val SLOW_STEP_MS = 30L

/**
 * A slider that shows what it sets while it is dragged, whatever that moves, its own row too (the interface's size):
 * from the finger taking it until it lifts, the row stays where and as big as it was, over everything, and the value
 * goes by where the finger is on that. [onStep] hears the newest value as often as it can be shown, [onSet] the one it
 * was let go at, once; a cancelled touch has [onStep] go back to the [value] it had. [shown] is a value as told,
 * [along] where it is on the track (0 to 1) and [at] the value there.
 */
@Composable
internal fun LiveSlideRow(
    label: String, value: Float, shown: (Float) -> String, along: (Float) -> Float, at: (Float) -> Float,
    onStep: (Float) -> Unit, onSet: (Float) -> Unit,
) {
    val density = LocalDensity.current
    var moved by remember { mutableStateOf<Float?>(null) }
    var held by remember { mutableStateOf<HeldRow?>(null) }
    // the row where it is laid out: its touch, which goes on whatever moves it
    val row = remember { arrayOfNulls<LayoutCoordinates>(1) }
    val now by rememberUpdatedState(value)
    val valueAt by rememberUpdatedState(at)
    val step by rememberUpdatedState(onStep)
    val set by rememberUpdatedState(onSet)
    val took = remember { floatArrayOf(value) }
    val finish = remember {
        { keep: Boolean ->
            val to = moved
            when {
                held == null || to == null -> {}
                keep -> set(to)
                else -> step(took[0])
            }
            held = null
            moved = null
        }
    }
    DisposableEffect(Unit) { onDispose { finish(false) } }
    LaunchedEffect(held) {
        if (held == null) return@LaunchedEffect
        // the newest value only, each shown before the next
        snapshotFlow { moved }.conflate().collect {
            val began = System.nanoTime()
            step(moved ?: return@collect)
            val set = System.nanoTime() - began
            // the frame that shows it, and the one after, as much later as that took
            val shows = withFrameNanos { it }
            val ms = (set + withFrameNanos { it } - shows) / 1_000_000L
            if (ms > SLOW_STEP_MS) delay(ms)
        }
    }
    val v = moved ?: value
    Box(Modifier.fillMaxWidth().height(SlideTall)) {
        // held, it keeps its density: one that changed would end the touch
        CompositionLocalProvider(LocalDensity provides (held?.density ?: density)) {
            Box(
                Modifier.matchParentSize().onGloballyPositioned { row[0] = it }
                    .pointerInput(Unit) {
                        detectTapGestures { p -> row[0]?.let { set(valueAt(heldRow(it, this).along(it.localToWindow(p).x))) } }
                    }
                    .pointerInput(Unit) {
                        fun move(p: Offset) {
                            val at = row[0]?.takeIf { it.isAttached } ?: return
                            held?.let { moved = valueAt(it.along(at.localToWindow(p).x)) }
                        }
                        detectHorizontalDragGestures(
                            onDragStart = { p ->
                                took[0] = now
                                held = row[0]?.let { heldRow(it, this) }
                                move(p)
                            },
                            onDragEnd = { finish(true) },
                            onDragCancel = { finish(false) },
                        ) { change, _ ->
                            change.consume()
                            move(change.position)
                        }
                    },
            ) {
                if (held == null) SlideLook(label, shown(v), along(v), Modifier.matchParentSize())
            }
        }
    }
    held?.let { h ->
        MenuLayerContent {
            CompositionLocalProvider(LocalDensity provides h.density) {
                SlideLook(label, shown(v), along(v), Modifier.inWindow(h.bounds).background(Pc.ActionsGroup.compositeOver(Pc.Panel.copy(alpha = 1f))))
            }
        }
    }
}

private fun heldRow(at: LayoutCoordinates, density: Density): HeldRow {
    val from = at.positionInWindow()
    return HeldRow(Rect(from.x, from.y, from.x + at.size.width, from.y + at.size.height), Density(density.density, density.fontScale))
}

/** Laid out at [bounds] in the window (pixels), wherever what holds it is. */
private fun Modifier.inWindow(bounds: Rect) = layout { measurable, _ ->
    val placed = measurable.measure(Constraints.fixed(bounds.width.roundToInt(), bounds.height.roundToInt()))
    layout(placed.width, placed.height) {
        val from = coordinates?.positionInWindow() ?: Offset.Zero
        placed.place((bounds.left - from.x).roundToInt(), (bounds.top - from.y).roundToInt())
    }
}
