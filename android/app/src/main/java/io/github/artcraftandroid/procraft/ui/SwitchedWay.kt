package io.github.artcraftandroid.procraft.ui

import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.animate
import androidx.compose.foundation.layout.Box
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer

/**
 * One thing over the canvas on its way from where it showed to where a switch has it: as far off its place as it still
 * is ([shift]). Moved any other way (dragged, the window turned) it is there at once.
 */
@Stable
internal class SwitchedWay(private var switch: Any?, private var to: Offset) {
    private var from = to

    /** How far along it is (0 to 1), eased. */
    var t by mutableFloatStateOf(1f)
        private set

    /** Counts the times it set out. */
    var run by mutableIntStateOf(0)
        private set

    val moves: Boolean get() = t < 1f

    /** How far from its place it shows now. */
    val shift: Offset get() = if (moves) (from - to) * (1f - t) else Offset.Zero

    /** Its place is [at] now, with [switch] as it is: on its way there if that was flipped, from where it shows. */
    fun aim(switch: Any?, at: Offset) {
        val shown = to + shift
        if (switch != this.switch) {
            this.switch = switch
            if ((shown - at).getDistance() >= 0.5f) {
                from = shown
                t = 0f
                run++
            }
        }
        to = at
    }

    suspend fun go(spec: AnimationSpec<Float> = Motion.bars()) {
        if (!moves) return
        animate(0f, 1f, animationSpec = spec) { at, _ -> t = at.coerceIn(0f, 1f) }
        t = 1f
    }
}

/** The way of what shows at [at] as [switch] is flipped ([SwitchedWay]), going on by itself. */
@Composable
internal fun rememberSwitchedWay(switch: Any?, at: Offset): SwitchedWay {
    val way = remember { SwitchedWay(switch, at) }
    way.aim(switch, at)
    LaunchedEffect(way.run) { way.go() }
    return way
}

/** A window that comes or goes as a switch is flipped, how much of it shows ([alpha]); torn off or closed, it does at once. */
@Stable
internal class SwitchedFade(private var switch: Any?, private var shows: Boolean) {
    private var from = 0f
    private var to = if (shows) 1f else 0f

    /** How far along it is (0 to 1), eased. */
    private var t by mutableFloatStateOf(1f)

    /** Counts the times it set out. */
    var run by mutableIntStateOf(0)
        private set

    val moves: Boolean get() = t < 1f
    val alpha: Float get() = from + (to - from) * t

    /** Whether it [shows] now, with [switch] as it is: faded there from how it is if that was flipped with it. */
    fun aim(switch: Any?, shows: Boolean) {
        val flipped = switch != this.switch
        this.switch = switch
        if (shows == this.shows) return
        this.shows = shows
        from = alpha
        to = if (shows) 1f else 0f
        t = if (flipped) 0f else 1f
        run++
    }

    suspend fun go(spec: AnimationSpec<Float> = Motion.referenceFade()) {
        if (!moves) return
        animate(0f, 1f, animationSpec = spec) { at, _ -> t = at.coerceIn(0f, 1f) }
        t = 1f
    }
}

/**
 * [content] for [window] while there is one: fading in and out as [switch] is flipped ([SwitchedFade]), as the app's own
 * windows do, there or gone at once otherwise. While it fades out it is the last there was.
 */
@Composable
internal fun <T : Any> SwitchedWindow(switch: Any?, window: T?, modifier: Modifier = Modifier, content: @Composable (T) -> Unit) {
    val fade = remember { SwitchedFade(switch, window != null) }
    fade.aim(switch, window != null)
    LaunchedEffect(fade.run) { fade.go() }
    val last = remember { arrayOfNulls<Any>(1) }
    if (window != null) last[0] = window
    if (window == null && !fade.moves) {
        last[0] = null
        return
    }
    @Suppress("UNCHECKED_CAST")
    val shown = last[0] as T? ?: return
    Box(modifier.graphicsLayer { alpha = fade.alpha }) { content(shown) }
}
