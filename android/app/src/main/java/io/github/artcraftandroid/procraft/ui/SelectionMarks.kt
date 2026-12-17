package io.github.artcraftandroid.procraft.ui

import android.graphics.BlurMaskFilter
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.selectMarkSegments
import io.github.artcraftandroid.procraft.tr
import kotlin.math.roundToInt

// What a selection being made and a transform's box show over the canvas, drawn one way in the full
// interface and the phone's (whose library compiles this file too).

internal val NodeBlue = Color(0xFF0171EA)
internal val Dash = Color(0xE6000000)
internal val DashGap = Color(0xE6FFFFFF)
private val NodeShadow = Color(0x1F000000)
private val StartDot = Color(0xFFC7C7C7)

/** The selection tool's hover mark: a thin dark line over a light edge, seen on any colour. */
private val MarkLine = Color(0x8C000000)
private val MarkEdge = Color(0x8CFFFFFF)

/** What the selection tool shows over the canvas while a selection is made, all in window pixels. */
internal data class SelectionMarks(
    /** The freehand path being drawn: dashed, its first point a dot to close it on. */
    val path: List<Offset> = emptyList(),
    /** The rectangle being dragged out between two points, or ([ellipse]) the ellipse in it. */
    val drag: Pair<Offset, Offset>? = null,
    val ellipse: Boolean = false,
    /** The shapes joined to the selection while the tool is open: their paths, dashed. */
    val outlines: List<List<Offset>> = emptyList(),
    /** The box round the strokes the selection takes on a plugin's layer: its four corners. */
    val taken: List<Offset> = emptyList(),
    /** Where a colour is picked, while its threshold is slid: a thin cross. */
    val picked: Offset? = null,
    /** Where a pen or a pointer hovers: the tool's mark, four short bars round a gap. */
    val hover: Offset? = null,
)

/** The [marks] over the canvas, read as they are drawn. */
@Composable
internal fun SelectionMarksOver(marks: () -> SelectionMarks) {
    Canvas(Modifier.fillMaxSize()) {
        val m = marks()
        selectionMarks(m, if (m.hover != null) selectMarkSegments() else emptyList())
    }
}

/** Draws [m]; [bars] are the hover mark's, as the core gives them (dp from where it points). */
internal fun DrawScope.selectionMarks(m: SelectionMarks, bars: List<Float> = emptyList()) {
    m.hover?.let { at ->
        for ((colour, width) in listOf(MarkEdge to 2.5.dp.toPx(), MarkLine to 1.dp.toPx())) {
            for (i in 0 until bars.size - 3 step 4) {
                drawLine(
                    colour,
                    Offset(at.x + bars[i].dp.toPx(), at.y + bars[i + 1].dp.toPx()),
                    Offset(at.x + bars[i + 2].dp.toPx(), at.y + bars[i + 3].dp.toPx()),
                    width,
                )
            }
        }
    }
    for (outline in m.outlines) if (outline.size >= 2) dashed(through(outline, closed = true))
    // the strokes taken: their box, as the transform box shows
    if (m.taken.size == 4) {
        dashed(through(m.taken, closed = true), 1.dp.toPx())
        for (c in m.taken) node(c, NodeBlue, 1f)
    }
    m.drag?.let { (a, b) ->
        val r = Rect(minOf(a.x, b.x), minOf(a.y, b.y), maxOf(a.x, b.x), maxOf(a.y, b.y))
        dashed(Path().apply { if (m.ellipse) addOval(r) else addRect(r) })
    }
    if (m.path.isNotEmpty()) {
        dashed(through(m.path, closed = false))
        drawCircle(StartDot, 5.5.dp.toPx(), m.path[0])
    }
    m.picked?.let { p ->
        val arm = 8.dp.toPx()
        val w = 1.dp.toPx()
        drawLine(Dash, Offset(p.x - arm, p.y), Offset(p.x + arm, p.y), w)
        drawLine(Dash, Offset(p.x, p.y - arm), Offset(p.x, p.y + arm), w)
    }
}

private fun through(points: List<Offset>, closed: Boolean) = Path().apply {
    moveTo(points[0].x, points[0].y)
    for (p in points.drop(1)) lineTo(p.x, p.y)
    if (closed) close()
}

/** A path drawn as the selection's outline: thin dark dashes over light ones. */
private fun DrawScope.dashed(path: Path, width: Float = 0.75.dp.toPx()) {
    val dash = 5.dp.toPx()
    drawPath(path, DashGap, style = Stroke(width, pathEffect = PathEffect.dashPathEffect(floatArrayOf(dash, dash), dash)))
    drawPath(path, Dash, style = Stroke(width, pathEffect = PathEffect.dashPathEffect(floatArrayOf(dash, dash), 0f)))
}

/** A node: a coloured dot on a white disc with a faint shadow, [scale] times its size (larger while held). */
internal fun DrawScope.node(at: Offset, color: Color, scale: Float) {
    nodeShadow(at, 5.5.dp.toPx() * scale)
    drawCircle(Color.White, 5.5.dp.toPx() * scale, at)
    drawCircle(color, 3.5.dp.toPx() * scale, at)
}

/** The faint shadow under a node [radius] big. */
internal fun DrawScope.nodeShadow(at: Offset, radius: Float) {
    drawIntoCanvas { canvas ->
        val paint = Paint().apply {
            color = NodeShadow
            asFrameworkPaint().maskFilter = BlurMaskFilter(1.dp.toPx(), BlurMaskFilter.Blur.NORMAL)
        }
        canvas.drawCircle(at, radius + 0.5.dp.toPx(), paint)
    }
}

/** What is said while a colour selection's [threshold] (0..1) is slid. */
internal fun selectionThresholdText(threshold: Float): String = tr("Selection Threshold {0}", "${(threshold * 1000).roundToInt() / 10f}%")
