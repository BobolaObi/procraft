package io.github.artcraftandroid.procraft.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.layout.positionOnScreen
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.SizeDragInterface
import kotlin.math.roundToInt
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** What the slider's window has round the slider. */
private val HeldRoom = 8.dp

/** How near the screen's edges the slider's window comes. */
private val HeldInset = 4.dp

/** Round the row at [row], as far out as the slider's window goes. */
internal fun roundRow(row: Rect, density: Density): Rect = with(density) { row.inflate(HeldRoom.toPx()) }

/** Where a slider's window goes: round the row at [row], moved as little as has it whole in [screen] (pixels). */
internal fun heldWindow(row: Rect, screen: Size, density: Density): Rect = with(density) {
    val r = roundRow(row, density)
    val inset = HeldInset.toPx()
    fun shift(from: Float, to: Float, most: Float) = if (to - from > most - 2f * inset) 0f else (inset - from).coerceAtLeast(0f) - (to - most + inset).coerceAtLeast(0f)
    r.translate(shift(r.left, r.right, screen.width), shift(r.top, r.bottom, screen.height))
}

/** How a slider taken is let go. */
private enum class LetGo { KEEP, BACK }

/**
 * A slider taken: its row as it was then ([row]: where it is in the window, pixels; [density]), the value it [had], what
 * the interface's size goes by if that is what it sets ([size]), and whether it is lifted out of its row in a [window]
 * (a tap only glides there), with what the canvas showed [behind] the row then.
 */
@Stable
private class Held(val row: Rect, val density: Density, val had: Float, val size: SizeDragInterface?, val window: Boolean, val behind: Deferred<Behind?>?) {
    /** What the canvas showed there, once it is copied. */
    var ground by mutableStateOf<Behind?>(null)

    /** Where the slider is, where the finger is on the row as it was. */
    var value by mutableStateOf(had)
    var letGo by mutableStateOf<LetGo?>(null)

    /** Where the row is laid out by the time the slider goes back into it, if it still is. */
    var home by mutableStateOf<Rect?>(row)

    /** How far out of its row the slider is (0 to 1). */
    val lift = Animatable(0f)

    /** Told to the plugin or put back: over but for going back into its row. */
    var over = false

    /** How far along its track (0 to 1) a finger at [x] in the window is, wherever the row has gone since. */
    fun along(x: Float): Float {
        val inset = with(density) { SlideInset.toPx() }
        return ((x - row.left - inset) / (row.width - 2f * inset)).coerceIn(0f, 1f)
    }
}

/** The interface, or a part of it, shown at [size] by a slider being dragged; null: as it is laid out. */
private fun showSize(drag: SizeDragInterface, size: Float?) {
    val part = drag.part()
    if (part == null) Pc.heldSize = size else Pc.heldPart = size?.let { part to it }
}

/**
 * A slider on a plugin's card. Dragged, the value goes by where the finger is on its row as that was when it was taken,
 * whatever the value moves, its own row too. One that [lifts] is meanwhile in a small floating window over everything,
 * where and as big as its row was, and then goes back into its row; any other stays in its row.
 *
 * A tap sends the knob there, but one on the knob itself does nothing, and the second of two quick ones there sets what
 * it starts at ([resetsTo], if it says so) at once, told to [onSet] as any value let go at. [onKnob]: whether a place on
 * the row (dp) is on the knob, that far along.
 *
 * One that sizes the interface ([sizing] gives what the size goes by) has it follow the finger smoothly, drawn at any
 * size on the way ([Pc.heldSize], [Pc.heldPart]): no plugin is told and nothing kept until it is let go, once
 * ([onSize]). Any other has [onStep] hear its value in each frame it changed, and [onSet] the one it was let go at. A
 * touch taken away puts back what it had. [shown] is a value as told, [along] where it is on the track (0 to 1) and [at]
 * the value there.
 */
@Composable
internal fun LiveSlideRow(
    label: String, value: Float, shown: (Float) -> String, along: (Float) -> Float, at: (Float) -> Float,
    onStep: (Float) -> Unit, onSet: (Float) -> Unit,
    onKnob: (x: Float, y: Float, width: Float, along: Float) -> Boolean,
    lifts: Boolean = false, resetsTo: Float? = null,
    sizing: () -> SizeDragInterface? = { null }, onSize: (Float) -> Unit = {},
) {
    val density = LocalDensity.current
    val laidOut = LocalInterfaceSize.current
    val scope = rememberCoroutineScope()
    var held by remember { mutableStateOf<Held?>(null) }
    // the row where it is laid out: its touch, which goes on whatever moves it
    val row = remember { arrayOfNulls<LayoutCoordinates>(1) }
    val now by rememberUpdatedState(value)
    val valueAt by rememberUpdatedState(at)
    val alongOf by rememberUpdatedState(along)
    val knobAt by rememberUpdatedState(onKnob)
    val floats by rememberUpdatedState(lifts)
    val reset by rememberUpdatedState(resetsTo)
    val step by rememberUpdatedState(onStep)
    val set by rememberUpdatedState(onSet)
    val sizes by rememberUpdatedState(sizing)
    val keepSize by rememberUpdatedState(onSize)
    val scaled by rememberUpdatedState(laidOut)
    val part by rememberUpdatedState(LocalDrawnPart.current)
    // what it was let go at told once, or what it had put back
    val finish = remember {
        { h: Held ->
            if (!h.over) {
                h.over = true
                val keep = h.letGo == LetGo.KEEP
                if (h.size != null) {
                    // drawn at the size it is then laid out at, in the same frame
                    if (keep) {
                        if (h.size.part() == null) Pc.sizeLetGo = Pc.heldSize
                        Pc.sizesAtOnce = true
                        keepSize(h.value)
                    }
                    showSize(h.size, null)
                } else if (keep) {
                    set(h.value)
                } else {
                    step(h.had)
                }
            }
        }
    }
    DisposableEffect(Unit) { onDispose { held?.let(finish) } }
    LaunchedEffect(held) {
        val h = held ?: return@LaunchedEffect
        if (h.window) {
            launch {
                // (copied from the press on, before it is dragged: a frame's wait at most, or it goes without)
                h.ground = withTimeoutOrNull(COPY_WAIT_MS) { h.behind?.await() }
                h.lift.animateTo(1f, Motion.sliderLift())
            }
        }
        var last = 0L
        var told = h.had
        while (true) {
            val frame = withFrameNanos { it }
            val goal = if (h.letGo == LetGo.BACK) h.had else h.value
            val there = if (h.size != null) {
                h.size.aim(goal)
                showSize(h.size, h.size.shown(if (last == 0L) FIRST_FRAME_S else (frame - last) / 1e9f))
                h.size.there()
            } else {
                if (goal != told && h.letGo == null) step(goal)
                told = goal
                true
            }
            last = frame
            if (!there) continue
            if (h.letGo != null) break
            // resting: until the finger moves or lifts
            snapshotFlow { h.value to h.letGo }.first { it.first != goal || it.second != null }
            last = 0L
        }
        finish(h)
        if (h.window) {
            // laid out for real by then, its row where the slider goes back into
            withFrameNanos { }
            withFrameNanos { }
            h.home = row[0]?.takeIf { it.isAttached }?.let { rowBounds(it) }
            Pc.sizeLetGo = null
            Pc.sizesAtOnce = false
            h.lift.animateTo(0f, Motion.sliderLift())
        } else {
            withFrameNanos { }
            withFrameNanos { }
            Pc.sizeLetGo = null
            Pc.sizesAtOnce = false
        }
        if (held === h) held = null
    }
    // what shows through a frosted panel under the row, copied as a finger comes down on it: the window's ground
    val backdrops = LocalBackdrops.current.takeIf { lifts && LocalPanelPaint.current.alpha < 1f }
    val behind = remember { arrayOfNulls<Deferred<Behind?>>(1) }
    fun take(here: Density, window: Boolean): Held? {
        val at = row[0]?.takeIf { it.isAttached } ?: return null
        val bounds = rowBounds(at)
        val shownAt = Density(here.density * heldScale(scaled) * heldPartScale(part), here.fontScale)
        // one still on its way is there at once
        val before = held?.also(finish)
        val had = if (before?.letGo == LetGo.KEEP) before.value else now
        return Held(bounds, shownAt, had, sizes(), window, behind[0])
    }
    val h = held
    Box(Modifier.fillMaxWidth().height(SlideTall)) {
        // held, it keeps its density: one that changed would end the touch
        CompositionLocalProvider(LocalDensity provides (h?.takeIf { it.letGo == null }?.density ?: density)) {
            Box(
                Modifier.matchParentSize().onGloballyPositioned { row[0] = it }
                    .pointerInput(backdrops) {
                        awaitEachGesture {
                            awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
                            behind[0] = row[0]?.takeIf { it.isAttached }?.let { at ->
                                backdrops?.copyBehind(roundRow(rowBounds(at), this).translate(at.positionOnScreen() - at.positionInWindow()))
                            }
                        }
                    }
                    .pointerInput(Unit) {
                        fun sendTo(p: Offset) {
                            val taken = take(this, window = false) ?: return
                            val along = taken.along(row[0]?.localToWindow(p)?.x ?: return)
                            val to = taken.size?.valueAt(along) ?: valueAt(along)
                            if (taken.size == null) {
                                held = null
                                set(to)
                            } else {
                                taken.value = to
                                taken.letGo = LetGo.KEEP
                                held = taken
                            }
                        }
                        detectKnobTaps(
                            onKnob = { p ->
                                val shows = held?.takeIf { it.letGo != LetGo.BACK }?.value ?: now
                                knobAt(p.x / this.density, p.y / this.density, size.width / this.density, alongOf(shows))
                            },
                            onTap = ::sendTo,
                            onDoubleTap = {
                                reset?.let {
                                    // one still on its way is there at once
                                    held?.also(finish)
                                    held = null
                                    Pc.sizeLetGo = null
                                    // at once, whatever it sizes
                                    Pc.sizesAtOnce = true
                                    set(it)
                                    scope.launch {
                                        withFrameNanos { }
                                        withFrameNanos { }
                                        Pc.sizesAtOnce = false
                                    }
                                }
                            },
                        )
                    }
                    .pointerInput(Unit) {
                        fun move(p: Offset) {
                            val at = row[0]?.takeIf { it.isAttached } ?: return
                            held?.takeIf { it.letGo == null }?.let {
                                val along = it.along(at.localToWindow(p).x)
                                it.value = it.size?.valueAt(along) ?: valueAt(along)
                            }
                        }
                        detectHorizontalDragGestures(
                            onDragStart = { p ->
                                held = take(this, window = floats)
                                move(p)
                            },
                            onDragEnd = { held?.let { if (it.letGo == null) it.letGo = LetGo.KEEP } },
                            onDragCancel = { held?.let { if (it.letGo == null) it.letGo = LetGo.BACK } },
                        ) { change, _ ->
                            change.consume()
                            move(change.position)
                        }
                    },
            ) {
                if (h == null || !h.window) {
                    val v = if (h == null) value else if (h.letGo == LetGo.BACK) h.had else h.value
                    CompositionLocalProvider(LocalDensity provides density) {
                        SlideLook(label, shown(v), along(v), Modifier.matchParentSize())
                    }
                }
            }
        }
    }
    if (h != null && h.window) HeldLayerContent { HeldSlider(h, label, shown, along) }
}

/** How long the first frame of a move counts as (s). */
private const val FIRST_FRAME_S = 1f / 120f

/** The longest a slider waits in its row for what is behind it to be copied (ms). */
private const val COPY_WAIT_MS = 60L

/** The slider [h] in its window, on its way out of its row or back into it. */
@Composable
private fun HeldSlider(h: Held, label: String, shown: (Float) -> String, along: (Float) -> Float) {
    val view = LocalView.current
    val window = remember(h) { heldWindow(h.row, Size(view.rootView.width.toFloat(), view.rootView.height.toFloat()), h.density) }
    // the slider in it: where its row was, moved with the window
    val slider = with(h.density) { Rect(window.left + HeldRoom.toPx(), window.top + HeldRoom.toPx(), window.right - HeldRoom.toPx(), window.bottom - HeldRoom.toPx()) }
    CompositionLocalProvider(LocalDensity provides h.density) {
        val (wide, tall) = with(h.density) { window.width.toDp() to window.height.toDp() }
        // as the row's own ground, to the pixel: the card's fill on the panel's, on what shows through that
        val (panel, group) = LocalPanelPaint.current to Pc.ActionsGroup
        // (one picture, the only thing the window is filled with: layers of it would show through each other as it fades)
        val ground = h.ground?.let { remember(it, panel, group) { it.under(panel, group) } }
        val fill = if (ground == null) group.compositeOver(panel.compositeOver(Pc.PopoverFill)) else Color.Transparent
        WindowLook(wide, tall, Modifier.inWindow(window).between(h, window, fades = true), fill) {
            if (ground != null) Canvas(Modifier.fillMaxSize()) { drawImage(ground.picture, ground.at) }
        }
        val v = if (h.letGo == LetGo.BACK) h.had else h.value
        SlideLook(label, shown(v), along(v), Modifier.inWindow(slider).between(h, slider, fades = h.home == null))
    }
}

/** This as it shows through [panel] and [group] on that. */
private fun Behind.under(panel: Color, group: Color): Behind {
    val seen = ImageBitmap(picture.width, picture.height, colorSpace = picture.colorSpace)
    val canvas = androidx.compose.ui.graphics.Canvas(seen)
    canvas.drawImage(picture, Offset.Zero, Paint())
    for (fill in listOf(panel, group)) canvas.drawRect(0f, 0f, picture.width.toFloat(), picture.height.toFloat(), Paint().apply { color = fill })
    return Behind(seen, at)
}

/** What is laid out at [out] drawn as far between its row and there as [h] is lifted. */
private fun Modifier.between(h: Held, out: Rect, fades: Boolean) = graphicsLayer {
    val p = h.lift.value
    val at = lerp(h.home ?: out, out, p)
    transformOrigin = TransformOrigin(0f, 0f)
    scaleX = at.width / out.width
    scaleY = at.height / out.height
    translationX = at.left - out.left
    translationY = at.top - out.top
    if (fades) alpha = p
}

/** Where the row laid out at [at] is drawn in the window (pixels). */
private fun rowBounds(at: LayoutCoordinates): Rect =
    Rect(at.localToWindow(Offset.Zero), at.localToWindow(Offset(at.size.width.toFloat(), at.size.height.toFloat())))

/** Laid out at [bounds] in the window (pixels), wherever what holds it is. */
private fun Modifier.inWindow(bounds: Rect) = layout { measurable, _ ->
    val placed = measurable.measure(Constraints.fixed(bounds.width.roundToInt(), bounds.height.roundToInt()))
    layout(placed.width, placed.height) {
        val from = coordinates?.positionInWindow() ?: Offset.Zero
        placed.place((bounds.left - from.x).roundToInt(), (bounds.top - from.y).roundToInt())
    }
}
