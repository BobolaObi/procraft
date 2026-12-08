package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextMeasurer
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.canvas.CanvasViewModel
import io.github.artcraftandroid.procraft.core.DrawnAlign
import io.github.artcraftandroid.procraft.core.DrawnOp
import io.github.artcraftandroid.procraft.core.DrawnPanel
import io.github.artcraftandroid.procraft.core.DrawnPointer
import io.github.artcraftandroid.procraft.core.DrawnRect
import kotlinx.coroutines.CancellationException

/**
 * A panel a plugin draws itself, while it shows: floating under the bar at the right as its panels
 * of rows do, its title and Done, then its picture, painted op by op in its points. Touches on the
 * picture go back to the plugin in its points; the size it is laid out at is told, so the plugin
 * draws for it.
 */
@Composable
fun DrawnPanelView(vm: CanvasViewModel, modifier: Modifier = Modifier) {
    val panel = vm.drawnPanel ?: return
    Popover(panel.width.dp + 20.dp, 0.dp, modifier, side = ArrowSide.NONE) {
        Row(Modifier.fillMaxWidth().height(52.dp).padding(start = 24.dp, end = 24.dp, top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(panel.title, color = Pc.PanelTitle, fontSize = 22.sp, fontWeight = FontWeight.Bold, maxLines = 1, modifier = Modifier.weight(1f))
            Text("Done", color = Pc.Accent, fontSize = 17.sp, maxLines = 1, modifier = Modifier.clickable { vm.closePluginPanel() })
        }
        Box(Modifier.padding(10.dp)) { DrawnPicture(vm, panel) }
    }
}

/** A drawn panel's picture, and its touches told back. */
@Composable
private fun DrawnPicture(vm: CanvasViewModel, panel: DrawnPanel) {
    val measurer = rememberTextMeasurer()
    val perPoint = LocalDensity.current.density
    Canvas(
        Modifier.size(panel.width.dp, panel.height.dp).clipToBounds()
            .onSizeChanged { vm.sizeDrawnPanel(it.width / perPoint, it.height / perPoint) }
            .pointerInput(panel.plugin, panel.id) {
                // in its points; the pen's pressure only from a pen
                fun tell(pointer: DrawnPointer, change: PointerInputChange) = vm.touchDrawnPanel(
                    pointer, change.position.x / density, change.position.y / density,
                    change.pressure.takeIf { change.type == PointerType.Stylus },
                )
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    tell(DrawnPointer.DOWN, down)
                    var last = down
                    try {
                        while (true) {
                            val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id }
                            if (change == null) {
                                tell(DrawnPointer.CANCEL, last)
                                break
                            }
                            last = change
                            change.consume()
                            if (!change.pressed) {
                                tell(DrawnPointer.UP, change)
                                break
                            }
                            if (change.positionChanged()) tell(DrawnPointer.MOVE, change)
                        }
                    } catch (e: CancellationException) {
                        // the panel went, or a gesture took the touch
                        tell(DrawnPointer.CANCEL, last)
                        throw e
                    }
                }
            },
    ) {
        val image = { asset: String -> vm.drawnPanelImage(panel.plugin, asset) }
        // what a clip holds for: the ops after it, until the next
        var clip: DrawnRect? = null
        val held = ArrayList<DrawnOp>()
        fun flush() {
            val r = clip
            if (r == null) {
                held.forEach { paintDrawn(it, measurer, image) }
            } else {
                clipRect(r.x * density, r.y * density, (r.x + r.width) * density, (r.y + r.height) * density) {
                    held.forEach { paintDrawn(it, measurer, image) }
                }
            }
            held.clear()
        }
        for (op in panel.ops) {
            if (op is DrawnOp.Clip) {
                flush()
                clip = op.rect
            } else {
                held.add(op)
            }
        }
        flush()
    }
}

/** A drawn panel's colour, 0xRRGGBBAA. */
private fun drawnColour(rgba: UInt): Color =
    Color((rgba shr 24).toInt() and 0xff, (rgba shr 16).toInt() and 0xff, (rgba shr 8).toInt() and 0xff, rgba.toInt() and 0xff)

/** One op of a drawn panel's picture painted, its points as this scope's dp. */
private fun DrawScope.paintDrawn(op: DrawnOp, measurer: TextMeasurer, image: (String) -> ImageBitmap?) {
    val d = density
    when (op) {
        is DrawnOp.Rect -> {
            val at = Offset(op.rect.x * d, op.rect.y * d)
            val size = Size(op.rect.width * d, op.rect.height * d)
            val corner = CornerRadius(op.radius * d)
            op.fill?.let { drawRoundRect(drawnColour(it), at, size, corner) }
            op.stroke?.let { drawRoundRect(drawnColour(it), at, size, corner, style = Stroke(op.width * d)) }
        }
        is DrawnOp.Line -> drawLine(drawnColour(op.colour), Offset(op.x1 * d, op.y1 * d), Offset(op.x2 * d, op.y2 * d), op.width * d, StrokeCap.Butt)
        is DrawnOp.Path -> {
            val path = Path()
            var i = 0
            while (i + 1 < op.points.size) {
                val x = op.points[i] * d
                val y = op.points[i + 1] * d
                if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
                i += 2
            }
            if (op.closed) path.close()
            op.fill?.let { drawPath(path, drawnColour(it)) }
            op.stroke?.let { drawPath(path, drawnColour(it), style = Stroke(op.width * d, join = StrokeJoin.Round)) }
        }
        is DrawnOp.Text -> {
            val laid = measurer.measure(op.text, TextStyle(color = drawnColour(op.colour), fontSize = (op.size * d).toSp()), softWrap = false, maxLines = 1)
            val width = laid.size.width.toFloat()
            val x = op.x * d - when (op.align) {
                DrawnAlign.START -> 0f
                DrawnAlign.MIDDLE -> width / 2f
                DrawnAlign.END -> width
            }
            // on its baseline at its point
            drawText(laid, topLeft = Offset(x, op.y * d - laid.firstBaseline))
        }
        is DrawnOp.Image -> image(op.asset)?.let {
            val r = op.rect
            drawImage(
                it,
                dstOffset = IntOffset((r.x * d).toInt(), (r.y * d).toInt()),
                dstSize = IntSize((r.width * d).toInt().coerceAtLeast(1), (r.height * d).toInt().coerceAtLeast(1)),
            )
        }
        is DrawnOp.Clip -> {}
    }
}
