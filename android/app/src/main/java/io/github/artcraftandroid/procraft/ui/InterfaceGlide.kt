package io.github.artcraftandroid.procraft.ui

import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.animate
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.unit.Constraints
import kotlin.math.roundToInt

/** Where and how big the interface shows: what it keeps [clear] of, its [size], and each part's next to the rest ([parts]). */
internal data class InterfacePlace(val clear: Clearance, val size: Float, val parts: List<Float>)

private fun between(a: Int, b: Int, t: Float): Int = (a + (b - a) * t).roundToInt()

private fun between(a: Float, b: Float, t: Float): Float = if (t >= 1f) b else a + (b - a) * t

/** [t] of the way (0 to 1) from this place to [to]. */
internal fun InterfacePlace.toward(to: InterfacePlace, t: Float): InterfacePlace {
    if (t >= 1f) return to
    val (a, b) = clear to to.clear
    return InterfacePlace(
        Clearance(between(a.left, b.left, t), between(a.top, b.top, t), between(a.right, b.right, t), between(a.bottom, b.bottom, t)),
        between(size, to.size, t),
        to.parts.mapIndexed { i, p -> between(parts.getOrElse(i) { p }, p, t) },
    )
}

/**
 * The interface on its way to where a plugin's switch or choice has it go. It is laid out where it ends up at once, and
 * the canvas with it, both once; what is over the canvas is shown on the way there, by where it is placed
 * ([shownOnItsWay]) and how big it is drawn ([Pc.glidingSize], [Pc.glidingParts]). Another change meanwhile goes on
 * from where it shows.
 */
@Stable
internal class InterfaceGlide(private var to: InterfacePlace) {
    private var from = to
    private var window: Any? = null

    /** How far along it is (0 to 1), eased. */
    var t by mutableFloatStateOf(1f)
        private set

    /** Counts the times it set out. */
    var run by mutableIntStateOf(0)
        private set

    val moves: Boolean get() = t < 1f

    /** What the interface keeps clear of as it shows now. */
    val clear: Clearance get() = from.toward(to, t).clear

    /**
     * Has it go to [place] in [window], as it is composed there: smoothly if a plugin moved it, at once if the window
     * is another, a slider had it there already ([Pc.sizesAtOnce]) or it doesn't show ([shows]).
     */
    fun aim(place: InterfacePlace, window: Any, shows: Boolean) {
        val turned = this.window != window
        this.window = window
        if (place == to && !turned) return
        // (what it keeps clear of changes with the window's own bars too: only a switch turns all of it on or off)
        val moved = place.size != to.size || place.parts != to.parts || place.clear.none != to.clear.none
        val smooth = moved && shows && !turned && !Pc.sizesAtOnce && Pc.heldSize == null && Pc.heldPart == null
        // (one on its way that is there at once sets out no more)
        if (smooth || moves) run++
        if (smooth) from = from.toward(to, t)
        to = place
        t = if (smooth) 0f else 1f
        Pc.sizesAtOnce = false
        if (smooth) Pc.sizeLetGo = place.size
        draw()
    }

    /** The sizes it is drawn at now, until it is there. */
    private fun draw() {
        val now = if (moves) from.toward(to, t) else null
        Pc.glidingSize = now?.size
        Pc.glidingParts = now?.parts
    }

    suspend fun go(spec: AnimationSpec<Float> = Motion.bars()) {
        if (!moves) return
        animate(0f, 1f, animationSpec = spec) { at, _ ->
            t = at.coerceIn(0f, 1f)
            draw()
        }
        t = 1f
        draw()
        if (Pc.sizeLetGo == to.size) Pc.sizeLetGo = null
    }

    /** How far past where it is laid out its left, top, right and bottom edges show now (pixels; less than nothing: short of it). */
    fun past(): Clearance {
        val now = clear
        return Clearance(to.clear.left - now.left, to.clear.top - now.top, to.clear.right - now.right, to.clear.bottom - now.bottom)
    }
}

/** The interface's way to [place] ([InterfaceGlide]), going on by itself while it [shows]. Goes before all that shows there. */
@Composable
internal fun rememberInterfaceGlide(place: InterfacePlace, shows: Boolean): InterfaceGlide {
    val glide = remember { InterfaceGlide(place) }
    val window = LocalConfiguration.current.let { listOf(it.screenWidthDp, it.screenHeightDp, it.densityDpi) }
    glide.aim(place, window, shows)
    LaunchedEffect(glide.run) { glide.go() }
    return glide
}

/** [content] told what the interface keeps clear of as [glide] shows it now. */
@Composable
internal fun OnItsWay(glide: InterfaceGlide, content: @Composable () -> Unit) = CompositionLocalProvider(LocalClearance provides glide.clear, content = content)

/**
 * Its content where [glide] shows it, inside the place it ends up in: in the room between the edges it keeps clear of
 * now, the band it no longer will be clear of still in the bar's colour.
 */
internal fun Modifier.shownOnItsWay(glide: InterfaceGlide): Modifier = drawBehind {
    if (!glide.moves) return@drawBehind
    val past = glide.past()
    val band = Pc.Bar.copy(alpha = 1f)
    if (past.top < 0) drawRect(band, size = Size(size.width, -past.top.toFloat()))
    if (past.bottom < 0) drawRect(band, topLeft = Offset(0f, size.height + past.bottom), size = Size(size.width, -past.bottom.toFloat()))
    if (past.left < 0) drawRect(band, size = Size(-past.left.toFloat(), size.height))
    if (past.right < 0) drawRect(band, topLeft = Offset(size.width + past.right, 0f), size = Size(-past.right.toFloat(), size.height))
}.layout { measurable, constraints ->
    val past = if (glide.moves) glide.past() else Clearance()
    if (past.none || !constraints.hasFixedWidth || !constraints.hasFixedHeight) {
        val placed = measurable.measure(constraints)
        layout(placed.width, placed.height) { placed.place(0, 0) }
    } else {
        val placed = measurable.measure(
            Constraints.fixed((constraints.maxWidth + past.left + past.right).coerceAtLeast(0), (constraints.maxHeight + past.top + past.bottom).coerceAtLeast(0)),
        )
        layout(constraints.maxWidth, constraints.maxHeight) { placed.place(-past.left, -past.top) }
    }
}
