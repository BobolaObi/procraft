package io.github.artcraftandroid.procraft.ui

import androidx.compose.animation.core.Animatable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionOnScreen

/**
 * Shows [content] for [target] unless it is [hidden]. The panels hanging from the top bar come and
 * go at once (as measured, within a frame); [content] still gets how opaque and
 * how big the panel is and where this host's top left is on the canvas (pixels), for its frosted
 * backdrop.
 */
@Composable
fun <T> PanelPresence(
    target: T,
    hidden: T,
    fading: Boolean = false,
    onFaded: () -> Unit = {},
    content: @Composable (shown: T, alpha: Float, scale: Float, origin: Offset) -> Unit,
) {
    var origin by remember { mutableStateOf(Offset.Zero) }
    // the last panel shown, which fades away when closed [fading] (then [onFaded])
    val last = remember { arrayOfNulls<Any>(1) }
    val fade = remember { Animatable(1f) }
    if (target != hidden) last[0] = target
    LaunchedEffect(target, fading) {
        if (target == hidden && fading) {
            fade.snapTo(1f)
            fade.animateTo(0f, Motion.panelFade())
            onFaded()
        } else {
            fade.snapTo(1f)
        }
    }
    @Suppress("UNCHECKED_CAST")
    val shown = if (target != hidden) target else if (fading) last[0] as T? ?: return else return
    // on the canvas, where the frost behind panels is (by the screen; without a canvas, less what
    // the interface keeps clear of)
    val corner = LocalClearance.current.corner
    val backdrops = LocalBackdrops.current
    Box(Modifier.fillMaxSize().onGloballyPositioned { origin = backdrops?.onCanvas(it.positionOnScreen()) ?: (it.positionOnScreen() - corner) }) {
        content(shown, if (target == hidden) fade.value else 1f, 1f, origin)
    }
}

/**
 * A menu (a popup) that grows out of [origin] (a point of the menu, in fractions of its size) as it
 * opens, and fades as it shrinks back towards it as it closes, staying up while it goes ([MenuGrowth],
 * given [askedAt]). [content] puts the popup up and gives its menu the [Modifier] it gets, which carries
 * how it looks now.
 */
@Composable
fun MenuPresence(open: Boolean, origin: TransformOrigin, askedAt: Long = 0L, content: @Composable (Modifier) -> Unit) = MenuGrowth(open, askedAt) { alpha, k ->
    var pivot by remember { mutableStateOf(Offset.Zero) }
    val corner = LocalClearance.current.corner
    val backdrops = LocalBackdrops.current
    val look = Modifier
        .onGloballyPositioned { c ->
            val at = backdrops?.onCanvas(c.positionOnScreen()) ?: (c.positionOnScreen() - corner)
            pivot = at + Offset(origin.pivotFractionX * c.size.width, origin.pivotFractionY * c.size.height)
        }
        .graphicsLayer {
            this.alpha = alpha
            scaleX = k
            scaleY = k
            transformOrigin = origin
        }
    ProvidePanelLook(PanelLook(alpha, k, pivot)) { content(look) }
}
