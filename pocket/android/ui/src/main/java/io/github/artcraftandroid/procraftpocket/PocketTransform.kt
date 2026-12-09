package io.github.artcraftandroid.procraftpocket

import android.graphics.BlurMaskFilter
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.drawscope.rotateRad
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.TransformBox
import io.github.artcraftandroid.procraft.core.TransformHandle
import io.github.artcraftandroid.procraft.core.TransformKind
import io.github.artcraftandroid.procraft.core.screenBox
import io.github.artcraftandroid.procraft.core.shownMeshPoints
import kotlin.math.atan2

/** Canvas point ([x], [y]) through the view [m] (`[a, b, c, d, e, f]`), in window pixels. */
fun canvasToWindow(x: Float, y: Float, m: List<Float>): Offset = Offset(m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])

/**
 * The transform box on screen, in window pixels: its corners (top left, top right, bottom right,
 * bottom left), and the blue nodes a touch takes, each with its handle: the corners, then the
 * middles of the edges (top, right, bottom, left); in a warp, its control points shown instead.
 */
class BoxNodes(val corners: List<Offset>, val nodes: List<Pair<TransformHandle, Offset>>, val warp: Boolean)

/**
 * Where [box] (canvas pixels) shows through the view [m] for [kind]: a warp with its 16 control
 * points shows those of them in [warpShown] (indices, row by row), any other kind the box's
 * corners and the middles of its edges. None without a whole box or view.
 */
fun boxNodes(kind: TransformKind, box: TransformBox, m: List<Float>, warpShown: List<Int>): BoxNodes? {
    if (m.size < 6 || box.corners.size < 8) return null
    val corners = List(4) { canvasToWindow(box.corners[2 * it], box.corners[2 * it + 1], m) }
    if (kind == TransformKind.WARP && box.mesh.size == 32) {
        val nodes = warpShown.filter { it in 0 until 16 }.map { i -> TransformHandle.Mesh(i.toUByte()) to canvasToWindow(box.mesh[2 * i], box.mesh[2 * i + 1], m) }
        return BoxNodes(corners, nodes, warp = true)
    }
    val edges = List(4) { i -> (corners[i] + corners[(i + 1) % 4]) / 2f }
    val nodes = corners.mapIndexed { i, p -> TransformHandle.Corner(i.toUByte()) to p } + edges.mapIndexed { i, p -> TransformHandle.Edge(i.toUByte()) to p }
    return BoxNodes(corners, nodes, warp = false)
}

// the box's colours, as the tablet draws them
private val NodeBlue = Color(0xFF0171EA)
private val RotateGreen = Color(0xFF00E607)
private val RotateLine = Color(0xFF00E400)
private val TurnOrange = Color(0xFFFEB800)
private val TurnLine = Color(0xFFFEBF00)
private val Dash = Color(0xE6000000)
private val DashGap = Color(0xE6FFFFFF)
private val NodeShadow = Color(0x1F000000)
private val MeshLine = Color(0xFF8B8B8B)
private val SnapGuideLight = Color(0xFFFF9500)
private val SnapGuideDark = Color(0xFFFF9F0A)

/** A held node is drawn this much larger. */
private const val HELD_SCALE = 1.5f

/** How long a let-go rotate or box-turning node takes to spring back (ms). */
private const val HANDLE_RETURN_MS = 500

/** A warp's corner handles, as its control points (top left, top right, bottom right, bottom left). */
private val WARP_CORNERS = listOf(0, 3, 15, 12)

/**
 * The transform box over the canvas while Transform is open: dashed edges, its nodes, the rotate
 * node above and the box-turning node below (a warp: its lines at the thirds and its corners).
 * The nodes keep their size at any zoom.
 */
@Composable
fun TransformOverlay(vm: PocketViewModel) {
    val box = vm.transformBox ?: return
    val m = vm.transformView
    val warpShown = remember { shownMeshPoints(false).map { it.toInt() } }
    val shown = boxNodes(vm.transformKind, box, m, warpShown) ?: return
    val density = LocalDensity.current.density
    val snapGuide = if (LocalPocketColors.current.light) SnapGuideLight else SnapGuideDark
    // a rotate or box-turning node let go away from its place springs back
    val letGo = vm.transformLetGo
    val back = remember(letGo) { Animatable(0f) }
    LaunchedEffect(letGo) {
        if (letGo != null) {
            back.animateTo(1f, tween(HANDLE_RETURN_MS))
            vm.transformLetGo = null
        }
    }
    val held = vm.transformHeld
    val around = if (shown.warp) null else screenBox(box.corners, m, density)
    // the rotate and box-turning nodes follow the touch while held
    fun placed(handle: TransformHandle, rest: Offset): Offset = when {
        held?.first == handle -> held.second
        letGo?.first == handle -> lerp(letGo.second, rest, back.value)
        else -> rest
    }
    fun scale(handle: TransformHandle): Float {
        val h = held?.first
        val holding = h == handle || (shown.warp && h is TransformHandle.Corner && handle == TransformHandle.Mesh(WARP_CORNERS[h.index.toInt() % 4].toUByte()))
        return if (holding) HELD_SCALE else 1f
    }
    Canvas(Modifier.fillMaxSize()) {
        val width = 1.dp.toPx()
        // the lines the box snapped onto, across the canvas, while it is held (under the box)
        val snaps = box.snapLines
        for (i in 0 until snaps.size / 4) {
            drawLine(snapGuide, canvasToWindow(snaps[4 * i], snaps[4 * i + 1], m), canvasToWindow(snaps[4 * i + 2], snaps[4 * i + 3], m), width)
        }
        if (shown.warp) {
            val grid = box.grid
            val perLine = grid.size / 2 / 8
            if (perLine >= 2) {
                for (line in 0 until 8) {
                    val path = Path()
                    for (k in 0 until perLine) {
                        val i = (line * perLine + k) * 2
                        val p = canvasToWindow(grid[i], grid[i + 1], m)
                        if (k == 0) path.moveTo(p.x, p.y) else path.lineTo(p.x, p.y)
                    }
                    drawPath(path, MeshLine, style = Stroke(width))
                }
            }
            for ((handle, p) in shown.nodes) node(p, NodeBlue, scale(handle))
            return@Canvas
        }
        val c = shown.corners
        val edge = Path().apply {
            moveTo(c[0].x, c[0].y)
            for (i in 1..3) lineTo(c[i].x, c[i].y)
            close()
        }
        val dash = 5.dp.toPx()
        drawPath(edge, DashGap, style = Stroke(width, pathEffect = PathEffect.dashPathEffect(floatArrayOf(dash, dash), dash)))
        drawPath(edge, Dash, style = Stroke(width, pathEffect = PathEffect.dashPathEffect(floatArrayOf(dash, dash), 0f)))
        val edges = shown.nodes.filter { it.first is TransformHandle.Edge }.map { it.second }
        if (around != null && around.rotate.size >= 2 && around.turn.size >= 2 && around.up.size >= 2 && edges.size == 4) {
            val rotate = placed(TransformHandle.Rotate, Offset(around.rotate[0], around.rotate[1]))
            val turn = placed(TransformHandle.TurnBox, Offset(around.turn[0], around.turn[1]))
            drawLine(RotateLine, edges[0], rotate, width)
            drawLine(TurnLine, edges[2], turn, width)
            for ((handle, p) in shown.nodes) node(p, NodeBlue, scale(handle))
            node(rotate, RotateGreen, scale(TransformHandle.Rotate))
            // the box-turning node is a square, turned with the box
            val k = scale(TransformHandle.TurnBox)
            rotateRad(atan2(around.up[0], -around.up[1]), turn) {
                shadow(turn, 5.5.dp.toPx() * k)
                val outer = 11.dp.toPx() * k
                drawRoundRect(Color.White, turn - Offset(outer / 2, outer / 2), Size(outer, outer), CornerRadius(2.5.dp.toPx() * k))
                val inner = 8.dp.toPx() * k
                drawRoundRect(TurnOrange, turn - Offset(inner / 2, inner / 2), Size(inner, inner), CornerRadius(1.dp.toPx() * k))
            }
        } else {
            for ((handle, p) in shown.nodes) node(p, NodeBlue, scale(handle))
        }
    }
}

/** A node: a coloured dot on a white disc with a faint shadow, [scale] times its size (larger while held). */
private fun DrawScope.node(at: Offset, color: Color, scale: Float) {
    shadow(at, 5.5.dp.toPx() * scale)
    drawCircle(Color.White, 5.5.dp.toPx() * scale, at)
    drawCircle(color, 3.5.dp.toPx() * scale, at)
}

private fun DrawScope.shadow(at: Offset, radius: Float) {
    drawIntoCanvas { canvas ->
        val paint = Paint().apply {
            color = NodeShadow
            asFrameworkPaint().maskFilter = BlurMaskFilter(1.dp.toPx(), BlurMaskFilter.Blur.NORMAL)
        }
        canvas.drawCircle(at, radius + 0.5.dp.toPx(), paint)
    }
}
