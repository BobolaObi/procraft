package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.tr
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraintsScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.QuickShapeInfo
import io.github.artcraftandroid.procraft.core.QuickShapeKind
import io.github.artcraftandroid.procraft.ui.PcIcons

/** The QuickShape bar, as measured on a 390 × 844 phone: a card 372 × 164.3 at x 9.3, its foot 8.7 above the screen's. */
object QuickShapeSize {
    val Inset = 9.3.dp
    /** What the screen's width keeps beside it: 372 wide on a 390 phone (9.3 left, 8.7 right). */
    val Sides = 18.dp
    val Height = 164.3.dp
    val Bottom = 8.7.dp
    val Corner = 32.dp
    /** The title "QuickShape" (~20, semibold) at 26.4 in, its cap 24.3 down; the kind (~12.5) under it, 47.7 down. */
    val TitleX = 26.4.dp
    val TitleCapTop = 24.3.dp
    const val TitleSize = 20f
    val KindTop = 47.7.dp
    const val KindSize = 12.5f
    /** Edit: a 53 × 35 capsule at 247.7, 19; Done: a 35 disc at 318.7, 19. */
    val EditX = 247.7.dp
    val EditWidth = 53.dp
    val ButtonTop = 19.dp
    val Button = 35.dp
    val DoneX = 318.7.dp
    /** The kinds: a segmented control 328 × 38.4 at 21.7, 67.3; the chosen pill 2 inside; 28 glyphs. */
    val SegmentX = 21.7.dp
    val SegmentTop = 67.3.dp
    val SegmentWidth = 328.dp
    val SegmentHeight = 38.4.dp
    val SegmentInset = 2.dp
    /** The chosen pill: #0A8BFD on both interfaces (the dark bar's measured too, not the dark accent). */
    val Chosen = Color(0xFF0A8BFD)
    val Glyph = 28.dp
    /** Edit's nodes: 11.3 across, a white ring round a 6.3 blue middle. */
    val Node = 11.3.dp
    val NodeMiddle = 6.3.dp
}

/** The bar on a [width] × [height] screen. */
fun quickShapeFrame(width: Dp, height: Dp): CardFrame =
    CardFrame(QuickShapeSize.Inset, height - QuickShapeSize.Bottom - QuickShapeSize.Height, width - QuickShapeSize.Sides, QuickShapeSize.Height)

/**
 * How much wider the bar's card is than on the 390 phone: Edit and Done keep their places from its
 * right edge, and the kinds stretch to keep their margins.
 */
fun quickShapeExtra(frame: CardFrame): Dp = frame.width - (PocketSize.ReferenceWidth - QuickShapeSize.Sides)

/**
 * Whether a touch holds the snapped shape [now] (none: no shape), [was] the shape before and
 * [wasHeld] whether it was held, a touch on the canvas or not ([touching]): a shape that snaps under
 * a touch is held until that touch lifts; one already open when a touch came (a node dragged) isn't.
 */
fun shapeHeldByTouch(now: QuickShapeInfo?, was: QuickShapeInfo?, wasHeld: Boolean, touching: Boolean): Boolean =
    now != null && touching && (was == null || wasHeld)

/**
 * The shape the bar shows: the snapped [shape] once no touch holds it ([held]). The bar comes up as
 * the stroke lifts: till then the screen's foot is the canvas's, where a second finger landing
 * makes the held shape perfect (and would otherwise tap the bar's kinds or Done).
 */
fun quickShapeBarShape(shape: QuickShapeInfo?, held: Boolean): QuickShapeInfo? = shape?.takeUnless { held }

/** What the bar calls a shape's kind, under its title. */
fun quickShapeName(kind: QuickShapeKind): String = when (kind) {
    QuickShapeKind.LINE -> tr("Line")
    QuickShapeKind.POLYLINE -> tr("Polyline")
    QuickShapeKind.ARC -> tr("Arc")
    QuickShapeKind.CURVE -> tr("Curve")
    QuickShapeKind.ELLIPSE -> tr("Ellipse")
    QuickShapeKind.CIRCLE -> tr("Circle")
    QuickShapeKind.TRIANGLE -> tr("Triangle")
    QuickShapeKind.EQUILATERAL_TRIANGLE -> tr("Equilateral Triangle")
    QuickShapeKind.QUADRILATERAL -> tr("Quadrilateral")
    QuickShapeKind.RECTANGLE -> tr("Rectangle")
    QuickShapeKind.SQUARE -> tr("Square")
}

private fun quickShapeGlyph(kind: QuickShapeKind): ImageVector = when (kind) {
    QuickShapeKind.LINE -> PcIcons.ShapeLine
    QuickShapeKind.POLYLINE, QuickShapeKind.CURVE -> PcIcons.ShapePolyline
    QuickShapeKind.ARC -> PcIcons.ShapeArc
    QuickShapeKind.ELLIPSE -> PcIcons.ShapeEllipse
    QuickShapeKind.CIRCLE -> PcIcons.ShapeCircle
    QuickShapeKind.TRIANGLE -> PcIcons.ShapeTriangle
    QuickShapeKind.EQUILATERAL_TRIANGLE -> PcIcons.ShapeEquilateral
    QuickShapeKind.QUADRILATERAL -> PcIcons.ShapeQuad
    QuickShapeKind.RECTANGLE -> PcIcons.ShapeRect
    QuickShapeKind.SQUARE -> PcIcons.ShapeSquare
}

/** The bar's colours, light and dark as measured (dark d12; its kinds' glyphs the cards'). */
internal data class ShapeBarColors(
    val card: Color, val rim: Color, val title: Color, val kind: Color, val button: Color, val buttonInk: Color,
    val track: Color, val glyph: Color, val done: Color, val doneInk: Color,
)

/** The light bar (f00-f08). */
internal val ShapeBarLight = ShapeBarColors(
    Color(0xFFECEFF0), Color(0xFFFBFBFB), Color(0xFF494C4A), Color(0xFF6E6E70), Color(0xFFE5E7E8), Color(0xFF494B4C), Color(0xFFE0E2E3), Color(0xFF393939),
    done = Color(0xFFE0E2E3), doneInk = Color(0xFF151718),
)

/** The dark bar (d12): card #262626 with a lighter rim, Edit and Done a little darker than it, the kinds' track #39383C. */
internal val ShapeBarDark = ShapeBarColors(
    Color(0xFF262626), Color(0xFF3B3B3B), Color(0xFFF3F3F3), Color(0xFFBDBDBD), Color(0xFF212121), Color(0xFFF3F3F3), Color(0xFF39383C), CardDark.glyph,
    done = Color(0xFF212121), doneInk = Color(0xFFF3F3F3),
)

@Composable
private fun shapeBarColors(): ShapeBarColors {
    return if (LocalPocketColors.current.light) ShapeBarLight else ShapeBarDark
}

/**
 * The QuickShape bar once a stroke has snapped and lifted: the title and the shape's kind, Edit (its nodes
 * shown on the shape, the label blue) and Done (kept as drawn), then the kinds it can be as icons,
 * the one shown chosen; a tap on another re-forms it at once.
 */
@Composable
fun BoxWithConstraintsScope.QuickShapeBar(vm: PocketViewModel) {
    val info = quickShapeBarShape(vm.quickShape, vm.quickShapeHeld) ?: return
    val c = LocalPocketColors.current
    val k = shapeBarColors()
    val s = QuickShapeSize
    val f = quickShapeFrame(maxWidth, maxHeight)
    val extra = quickShapeExtra(f)
    if (vm.shapeEditing) ShapeNodes(info.handles)
    val shape = SmoothCornerShape(s.Corner)
    Box(Modifier.offset(f.x, f.y).size(f.width, f.height).clip(shape).background(k.card).border(1.dp, k.rim, shape).pointerInput(Unit) { detectTapGestures { } }) {
        Text(tr("QuickShape"), Modifier.offset(s.TitleX, s.TitleCapTop - 5.dp), color = k.title, fontSize = s.TitleSize.sp, fontWeight = FontWeight.SemiBold, letterSpacing = PocketSize.TitleTracking, maxLines = 1)
        Text(quickShapeName(info.kind), Modifier.offset(s.TitleX, s.KindTop - 3.dp), color = k.kind, fontSize = s.KindSize.sp, maxLines = 1)
        Box(
            Modifier.offset(stretched(s.EditX, extra), s.ButtonTop).size(s.EditWidth, s.Button).clip(CircleShape).background(k.button).clickable { vm.shapeEditing = !vm.shapeEditing },
            contentAlignment = Alignment.Center,
        ) { Text(tr("Edit"), color = if (vm.shapeEditing) Color(0xFF0081F5) else k.buttonInk, fontSize = 15.sp, maxLines = 1) }
        Box(
            Modifier.offset(stretched(s.DoneX, extra), s.ButtonTop).size(s.Button).clip(CircleShape).background(k.done).clickable { vm.shapeDone() },
            contentAlignment = Alignment.Center,
        ) { Icon(PcIcons.Tick, tr("Done"), Modifier.size(20.dp), tint = k.doneInk) }
        Row(Modifier.offset(s.SegmentX, s.SegmentTop).size(stretched(s.SegmentWidth, extra), s.SegmentHeight).clip(CircleShape).background(k.track).padding(s.SegmentInset)) {
            for (kind in info.choices) {
                val chosen = kind == info.kind
                Box(
                    Modifier.weight(1f).fillMaxHeight().clip(CircleShape).background(if (chosen) s.Chosen else Color.Transparent).clickable { vm.chooseShape(kind) },
                    contentAlignment = Alignment.Center,
                ) { Icon(quickShapeGlyph(kind), quickShapeName(kind), Modifier.size(s.Glyph), tint = if (chosen) Color.White else k.glyph) }
            }
        }
    }
}

/** Edit's nodes at [handles] (window pixels, x and y in turn): white rings round blue middles. */
@Composable
private fun ShapeNodes(handles: List<Float>) {
    val density = LocalDensity.current.density
    val s = QuickShapeSize
    Canvas(Modifier.fillMaxSize()) {
        val ring = s.Node.value * density / 2f
        val middle = s.NodeMiddle.value * density / 2f
        for (i in 0 until handles.size / 2) {
            val at = Offset(handles[i * 2], handles[i * 2 + 1])
            drawCircle(Color(0x40000000), ring + density * 0.6f, at)
            drawCircle(Color.White, ring, at)
            drawCircle(Color(0xFF116FE0), middle, at)
        }
    }
}
