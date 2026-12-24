package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.unit.dp

/** How near its middle a finger takes a slider's knob. */
internal val KnobReach = 16.dp

/**
 * Taps on a slider's row: one on its knob ([onKnob] for a place) does nothing, the second of two on it, begun as soon
 * after the first as a double-tap is, is [onDoubleTap] as it lifts, and one anywhere else is [onTap] as it lifts. A
 * drag, which takes the touch for itself, is none, and nothing counts on past it.
 */
internal suspend fun PointerInputScope.detectKnobTaps(onKnob: PointerInputScope.(Offset) -> Boolean, onTap: (Offset) -> Unit, onDoubleTap: () -> Unit) {
    var tapped: Long? = null
    awaitEachGesture {
        val down = awaitFirstDown()
        down.consume()
        val before = tapped?.takeIf { down.uptimeMillis - it <= viewConfiguration.doubleTapTimeoutMillis }
        tapped = null
        val on = this@detectKnobTaps.onKnob(down.position)
        val up = waitForUpOrCancellation() ?: return@awaitEachGesture
        up.consume()
        when {
            !on -> onTap(up.position)
            before != null -> onDoubleTap()
            else -> tapped = up.uptimeMillis
        }
    }
}
