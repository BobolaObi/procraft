package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** A box on the screen, its left, top, right and bottom edges (points or pixels, as given). */
data class Edges(val left: Float, val top: Float, val right: Float, val bottom: Float) {
    /** Whether it and [o] share any of the screen. */
    fun meets(o: Edges): Boolean = left < o.right && o.left < right && top < o.bottom && o.top < bottom

    fun scaled(by: Float): Edges = Edges(left * by, top * by, right * by, bottom * by)
}

/** Where the tool cluster's top left sits: under the safe area at the left, or beside it on a turned phone (63, 24). */
fun clusterOrigin(landscape: Boolean, safeStart: Dp, safeTop: Dp): Pair<Dp, Dp> =
    if (landscape) safeStart + 16.dp to 24.dp else PocketSize.ClusterInset to safeTop

/**
 * The side bar's sliders' top left corners on a [width] × [height] screen: the size slider, then
 * the second one if it shows ([second]). Upright they stand centred down the left edge (the right
 * edge for the right hand); on a turned phone just inside the safe area, at 108 and 240.
 */
fun sideSliderSpots(width: Dp, height: Dp, landscape: Boolean, safeStart: Dp, rightHanded: Boolean, second: Boolean): List<Pair<Dp, Dp>> {
    val (top1, top2) = if (landscape) 108.dp to 240.dp else sideSliderTops(height)
    val x = if (landscape) (safeStart - 6.dp).coerceAtLeast(PocketSize.SliderX) else PocketSize.SliderX
    val left = if (rightHanded) width - x - PocketSize.SliderWidth else x
    return listOf(left to top1) + if (second) listOf(left to top2) else emptyList()
}

/**
 * What Auto-hide Interface steps aside while a stroke is laid: the cluster (at [cluster], [expanded]
 * or not) and the side bar's sliders at [sliders], in points.
 */
fun barEdges(cluster: Pair<Dp, Dp>?, expanded: Boolean, sliders: List<Pair<Dp, Dp>>): List<Edges> {
    val out = ArrayList<Edges>()
    if (cluster != null) {
        val (w, h) = clusterSize(expanded)
        out += Edges(cluster.first.value, cluster.second.value, (cluster.first + w).value, (cluster.second + h).value)
    }
    for ((x, y) in sliders) out += Edges(x.value, y.value, (x + PocketSize.SliderWidth).value, (y + PocketSize.SliderHeight).value)
    return out
}

/** The canvas's box on the window: its [width] × [height] corners through the view's [matrix] (a, b, c, d, e, f). */
fun canvasEdges(matrix: List<Float>, width: Int, height: Int): Edges? {
    if (matrix.size < 6 || width <= 0 || height <= 0) return null
    val corners = listOf(0f to 0f, width.toFloat() to 0f, 0f to height.toFloat(), width.toFloat() to height.toFloat())
        .map { (x, y) -> (matrix[0] * x + matrix[2] * y + matrix[4]) to (matrix[1] * x + matrix[3] * y + matrix[5]) }
    return Edges(corners.minOf { it.first }, corners.minOf { it.second }, corners.maxOf { it.first }, corners.maxOf { it.second })
}

/** Whether any of [bars] covers some of [canvas]. */
fun barsCover(canvas: Edges?, bars: List<Edges>): Boolean = canvas != null && bars.any { it.meets(canvas) }
