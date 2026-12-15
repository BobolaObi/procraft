package io.github.artcraftandroid.procraft.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathFillType
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.LayerInfo
import io.github.artcraftandroid.procraft.core.PluginBadge

// How both interfaces show what plugins make of layers: a kind's badge on its layers' thumbnails and beside the kind in
// the Layers' +, and the colour a plugin labels a layer with down the left edge of its row.

/** A plugin's menu choice's icon: its path data on the icons' 24-unit grid, filled even-odd, tinted where it shows. */
fun pluginChoiceIcon(d: String): ImageVector =
    ImageVector.Builder(name = "plugin choice", defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f) // i18n: literal
        .addPath(pathData = addPathNodes(d), pathFillType = PathFillType.EvenOdd, fill = SolidColor(Color.White))
        .build()

/** How wide the colour a plugin labels a layer with shows, down the left edge of its row. */
val LayerLabelWidth = 5.dp

/** The colour a plugin labels a layer with ([label], 0xRRGGBB, as its `layer_label` hook answers), opaque; none while none does. */
fun layerLabelColour(label: UInt?): Color? = label?.let { Color(0xFF000000L or it.toLong()) }

/** The colour a plugin labels [l] with, if one does, down the left edge of its row (over the row's fill, under its content). */
fun Modifier.labelled(l: LayerInfo): Modifier {
    val colour = layerLabelColour(l.label) ?: return this
    return drawBehind { drawRect(colour, size = Size(LayerLabelWidth.toPx(), size.height)) }
}

/** A kind's badge on a layer's thumbnail: 18 by 14, 3 in from its bottom right corner. */
val ThumbBadgeWidth = 18.dp
val ThumbBadgeHeight = 14.dp
val ThumbBadgeInset = 3.dp

/** The badge behind a plugin's layer's glyph on its thumbnail. */
val ThumbBadgeBehind = Color(0x99000000)

/** A plugin's layer's [badge] in the bottom right corner of its thumbnail: its lines white, 1.5 thick, on a dark rounded box. */
@Composable
fun BoxScope.ThumbnailBadge(badge: PluginBadge) {
    Canvas(Modifier.align(Alignment.BottomEnd).padding(ThumbBadgeInset).size(ThumbBadgeWidth, ThumbBadgeHeight)) {
        drawRoundRect(ThumbBadgeBehind, cornerRadius = CornerRadius(4.dp.toPx()))
        badgeDrawing(badge, Color.White, 1.5.dp.toPx())
    }
}

/**
 * A plugin's [badge]'s lines and dots in [ink] over the whole of this scope (its box, 0 to 1 across and down): its lines
 * [width] thick, its dots squares twice that across.
 */
fun DrawScope.badgeDrawing(badge: PluginBadge, ink: Color, width: Float) {
    val (w, h) = size.width to size.height
    for (line in badge.lines) {
        val p = line.points
        if (p.size < 4) continue
        val path = Path().apply {
            moveTo(w * p[0], h * p[1])
            var i = 2
            while (i + 1 < p.size) {
                if (line.curved && i + 5 < p.size) {
                    cubicTo(w * p[i], h * p[i + 1], w * p[i + 2], h * p[i + 3], w * p[i + 4], h * p[i + 5])
                    i += 6
                } else {
                    lineTo(w * p[i], h * p[i + 1])
                    i += 2
                }
            }
        }
        drawPath(path, ink, style = Stroke(width))
    }
    val node = width * 2
    for (i in 0 until badge.dots.size / 2) {
        val (x, y) = w * badge.dots[2 * i] to h * badge.dots[2 * i + 1]
        drawRect(ink, Offset(x - node / 2, y - node / 2), Size(node, node))
    }
}
