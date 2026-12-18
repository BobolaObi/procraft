package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerInputChange

/**
 * How far from its square's middle a disc picker takes a touch (pixels): to the ring's outer edge ([ringOuter]), as it
 * shows pinched ([zoom]: the ring shrinks a little past the disc's own size), or as far as the disc grown over it
 * reaches ([discEdge]).
 */
internal fun pickerReach(ringOuter: Float, discEdge: Float, zoom: Float): Float = maxOf(ringOuter * minOf(zoom, 1f), discEdge)

/**
 * A disc picker's first touch, if it lands within [reach] (pixels) of its square's middle: the ring's or the disc's,
 * taken. One further out, in the square's corners round the ring, is left to the list the picker lies in, so a drag
 * from there scrolls it, and none comes back. On a short screen (a phone) the panel's list scrolls and is mostly the
 * disc: the square took every touch, and a scroll could start only from a few points beside it.
 */
internal suspend fun AwaitPointerEventScope.awaitPickerDown(reach: Float): PointerInputChange? {
    val down = awaitFirstDown()
    val centre = Offset(size.width / 2f, size.height / 2f)
    if ((down.position - centre).getDistance() > reach) return null
    down.consume()
    return down
}
