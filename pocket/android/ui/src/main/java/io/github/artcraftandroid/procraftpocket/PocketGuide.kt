package io.github.artcraftandroid.procraftpocket

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraintsScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.GuideInfo
import io.github.artcraftandroid.procraft.core.GuideType
import io.github.artcraftandroid.procraft.core.SymmetryType
import io.github.artcraftandroid.procraft.ui.PcIcons

/** The Drawing Guide editor's page, as measured on a 390 × 844-pt phone: places from its card's top (352.8 there). */
object GuideSize {
    // the kinds: a track 344 × 38.5 from 86, the chosen one a blue capsule 2 inside its quarter
    val KindsTop = 86.dp
    val KindsInset = 15.dp
    val KindsHeight = 38.5.dp
    val KindsPad = 2.dp
    val KindsPadX = 2.3.dp
    val Glyph = 28.dp

    // the rows' card, 344 wide from 136.2, to 30.7 above the card's foot; rows 63.25 apart
    val RowsTop = 136.2.dp
    val RowsInset = 15.dp
    val RowsBottom = 30.7.dp
    val RowsCorner = 20.dp
    val RowPitch = 63.25.dp
    val Line = 0.75.dp
    val LineInset = 15.7.dp

    // in a row, from its top: the name's middle, the slider's middle; the colour bar's middle
    val LabelX = 16.dp
    val LabelMid = 23.dp
    val TrackMid = 39.5.dp
    val TrackStart = 15.7.dp
    val TrackEnd = 20.5.dp
    val TrackHeight = 2.7.dp
    val ValueEnd = 25.5.dp
    val ThumbWidth = 15.dp
    val ThumbHeight = 9.6.dp
    val HueMid = 31.5.dp
    val HueStart = 13.dp
    val HueEnd = 25.3.dp
    val HueHeight = 5.6.dp

    // Grid size's value in a pill 23.7 tall, 11.3 under the row's top, 18 in from the right
    val PillTop = 11.3.dp
    val PillHeight = 23.7.dp
    val PillEnd = 18.dp
    val PillPad = 14.dp

    // a switch 14.3 in from the right, centred down its row
    val SwitchEnd = 14.3.dp

    // Symmetry's type: a capsule 13 tall, 26 under the row's top; the chevron 287 from the rows' left
    val CapsuleTop = 26.dp
    val CapsuleHeight = 13.dp
    val ChevronX = 287.dp
    val ChevronTop = 39.dp

    // Type of Symmetry: rows 42.3 tall from 73.7, a tick 20 in from the right
    val TypeRowsTop = 73.7.dp
    val TypeRow = 42.3.dp
    val TickEnd = 20.dp
    val BackX = 15.3.dp
}

/** The kinds, in the track's order: 2D grid, isometric, perspective, symmetry. */
val GUIDE_KINDS = listOf(GuideType.GRID, GuideType.ISOMETRIC, GuideType.PERSPECTIVE, GuideType.SYMMETRY)

/** The types of symmetry and their names. */
val SYMMETRY_TYPES = listOf(SymmetryType.VERTICAL to "Vertical", SymmetryType.HORIZONTAL to "Horizontal", SymmetryType.QUADRANT to "Quadrant", SymmetryType.RADIAL to "Radial")

/** What a guide editor's row is. */
sealed class GuideRow {
    object Colour : GuideRow()
    object Opacity : GuideRow()
    object Thickness : GuideRow()
    object GridSize : GuideRow()
    object Rotational : GuideRow()
    object Assisted : GuideRow()
    object TypeOfSymmetry : GuideRow()
}

/** The rows a [kind] of guide has, top to bottom. */
fun guideRows(kind: GuideType): List<GuideRow> = when (kind) {
    GuideType.GRID, GuideType.ISOMETRIC -> listOf(GuideRow.Colour, GuideRow.Opacity, GuideRow.Thickness, GuideRow.GridSize, GuideRow.Assisted)
    GuideType.PERSPECTIVE -> listOf(GuideRow.Colour, GuideRow.Opacity, GuideRow.Thickness, GuideRow.Assisted)
    GuideType.SYMMETRY -> listOf(GuideRow.Colour, GuideRow.Opacity, GuideRow.Thickness, GuideRow.Rotational, GuideRow.Assisted, GuideRow.TypeOfSymmetry)
}

/** The rows' card's height on a card [f]: it reaches to 30.7 above the card's foot, its rows scrolling inside. */
fun guideRowsHeight(f: CardFrame): Dp = (f.height - GuideSize.RowsTop - GuideSize.RowsBottom).coerceAtLeast(0.dp)

/** Symmetry's row: "Symmetry: Vertical". */
fun symmetryText(t: SymmetryType): String = "Symmetry: " + (SYMMETRY_TYPES.firstOrNull { it.first == t }?.second ?: "Vertical")

/** The colour bar's stops, as the engine's (dark through blue, green, orange, red, pink, white). */
private val HUES = listOf(
    0xFF05040A, 0xFF010C2C, 0xFF001857, 0xFF083984, 0xFF128BB6, 0xFF19C6CB, 0xFF1BD0B8, 0xFF2FD083, 0xFF67C064, 0xFFBC9B4C, 0xFFCE9049,
    0xFFD97644, 0xFFDA574A, 0xFFDC414D, 0xFFE53D71, 0xFFEC36AB, 0xFFF534DE, 0xFFF55CF9, 0xFFFB92FD, 0xFFFCCAFF, 0xFFE8E1E9,
).map { Color(it) }

/** The handles' fills: the turn's green, the centre's blue. */
private val NodeTurn = Color(0xFF30D158)
private val NodeCentre = Color(0xFF0A84FF)

/** The guide's lines over the canvas while it is on, and its handles while it is edited. */
@Composable
fun GuideOverlay(vm: PocketViewModel) {
    val g = vm.guide ?: return
    if (!g.on && !vm.guideEditing) return
    val density = LocalDensity.current.density
    val colour = Color(g.color.getOrElse(0) { 0f }, g.color.getOrElse(1) { 0f }, g.color.getOrElse(2) { 0f }, g.opacity.coerceIn(0f, 1f))
    Canvas(Modifier.fillMaxSize()) {
        val width = guideLineWidth(g.thickness) * density
        val l = g.lines
        for (i in 0 until l.size / 4) drawLine(colour, Offset(l[i * 4], l[i * 4 + 1]), Offset(l[i * 4 + 2], l[i * 4 + 3]), width)
        if (vm.guideEditing) {
            fun node(at: Offset, fill: Color) {
                drawCircle(Color.White, 7.dp.toPx(), at)
                drawCircle(fill, 5.dp.toPx(), at)
            }
            if (g.kind == GuideType.PERSPECTIVE) {
                for (i in 0 until g.vanishing.size / 2) node(Offset(g.vanishing[i * 2], g.vanishing[i * 2 + 1]), NodeCentre)
            } else {
                if (g.handle.size >= 2) node(Offset(g.handle[0], g.handle[1]), NodeTurn)
                if (g.centre.size >= 2) node(Offset(g.centre[0], g.centre[1]), NodeCentre)
            }
        }
    }
}

/** A guide line's width in points for its thickness (0..1). */
fun guideLineWidth(thickness: Float): Float = 0.25f + 1.5f * thickness.coerceIn(0f, 1f)

/**
 * The Drawing Guide editor: the bar at the bottom, pulled up into its card (the kinds, the colour
 * bar, Opacity and Thickness, the grid's size, the kind's own switches); Type of Symmetry over it.
 * The canvas's touches drag the guide's handles meanwhile.
 */
@Composable
fun BoxWithConstraintsScope.GuideEditor(vm: PocketViewModel) {
    if (!vm.guideEditing) return
    val g = vm.guide ?: return
    val k = cardColors()
    when {
        vm.symmetryTypeOpen -> {
            val f = cardFrame(maxWidth, maxHeight - footButtons(), CardSize.SymmetryHeight)
            ToolCard(k, f, { if (!it) vm.symmetryTypeOpen = false }, { SymmetryTypeHeader(k) { vm.symmetryTypeOpen = false } }) {
                SymmetryTypes(vm, g, k, f)
            }
        }
        vm.guideTall -> {
            val f = cardFrame(maxWidth, maxHeight - footButtons(), CardSize.GuideHeight)
            ToolCard(k, f, { vm.guideTall = it }, { CardHeader("Drawing Guide", k, f) { vm.closeGuideEditor(it) } }) {
                GuideKinds(vm, g, k, f)
                GuideRows(vm, g, k, f)
            }
        }
        else -> CardBar("Drawing Guide", k, cardBarFrame(maxWidth, maxHeight - footButtons()), { vm.guideTall = it }) { vm.closeGuideEditor(it) }
    }
}

/** The kinds' track: an icon each, the chosen one white on a blue capsule. */
@Composable
private fun GuideKinds(vm: PocketViewModel, g: GuideInfo, k: CardColors, f: CardFrame) {
    val c = LocalPocketColors.current
    Row(
        Modifier.offset(GuideSize.KindsInset, GuideSize.KindsTop).width(f.width - GuideSize.KindsInset * 2).height(GuideSize.KindsHeight)
            .clip(CircleShape).background(k.guideGroup),
    ) {
        GUIDE_KINDS.forEach { kind ->
            val chosen = kind == g.kind
            Box(
                Modifier.weight(1f).fillMaxSize().padding(horizontal = GuideSize.KindsPadX, vertical = GuideSize.KindsPad).clip(CircleShape).background(if (chosen) c.accent else Color.Transparent).clickable { vm.chooseGuideKind(kind) },
                contentAlignment = Alignment.Center,
            ) {
                Icon(kindIcon(kind), kindName(kind), Modifier.size(GuideSize.Glyph), tint = if (chosen) c.onAccent else k.glyph)
            }
        }
    }
}

private fun kindIcon(kind: GuideType): ImageVector = when (kind) {
    GuideType.GRID -> PcIcons.GuideGrid
    GuideType.ISOMETRIC -> PcIcons.GuideIsometric
    GuideType.PERSPECTIVE -> PcIcons.ChromaPerspective
    GuideType.SYMMETRY -> PcIcons.GuideSymmetry
}

fun kindName(kind: GuideType): String = when (kind) {
    GuideType.GRID -> "2D"
    GuideType.ISOMETRIC -> "Iso"
    GuideType.PERSPECTIVE -> "Perspective"
    GuideType.SYMMETRY -> "Symmetry"
}

/** The kind's rows in their card, scrolling when they don't fit. */
@Composable
private fun GuideRows(vm: PocketViewModel, g: GuideInfo, k: CardColors, f: CardFrame) {
    val rows = guideRows(g.kind)
    val width = f.width - GuideSize.RowsInset * 2
    Column(
        Modifier.offset(GuideSize.RowsInset, GuideSize.RowsTop).width(width).height(guideRowsHeight(f))
            .clip(RoundedCornerShape(GuideSize.RowsCorner)).background(k.guideGroup).verticalScroll(rememberScrollState()),
    ) {
        rows.forEachIndexed { i, row ->
            Box(Modifier.fillMaxWidth().height(GuideSize.RowPitch)) {
                if (i > 0) Box(Modifier.padding(horizontal = GuideSize.LineInset).fillMaxWidth().height(GuideSize.Line).background(k.line))
                when (row) {
                    GuideRow.Colour -> HueBar(g) { vm.changeGuide { s -> s.setGuideLook(g.opacity, g.thickness, g.size, it) } }
                    GuideRow.Opacity -> GuideSlider("Opacity", g.opacity, percentText(g.opacity), k) { vm.changeGuide { s -> s.setGuideLook(it, g.thickness, g.size, g.hue) } }
                    GuideRow.Thickness -> GuideSlider("Thickness", g.thickness, percentText(g.thickness), k) { vm.changeGuide { s -> s.setGuideLook(g.opacity, it, g.size, g.hue) } }
                    GuideRow.GridSize -> GuideSlider("Grid size", g.sizeSlider, g.sizeLabel, k, pill = true) { vm.changeGuide { s -> s.setGuideSizeSlider(it) } }
                    GuideRow.Rotational -> GuideSwitch("Rotational Symmetry", g.rotational, k) { vm.changeGuide { s -> s.setGuideSymmetry(g.symmetry, it) } }
                    GuideRow.Assisted -> GuideSwitch("Assisted Drawing", g.assisted, k) { vm.changeGuide { s -> s.setGuideAssisted(it) } }
                    GuideRow.TypeOfSymmetry -> SymmetryTypeRow(g.symmetry, k) { vm.symmetryTypeOpen = true }
                }
            }
        }
    }
}

/** A drag along a slider's box: [change] gets where, 0..1 between [start] and [end] in from its ends. */
private fun Modifier.slide(start: Dp, end: Dp, change: (Float) -> Unit): Modifier = pointerInput(Unit) {
    awaitEachGesture {
        val down = awaitFirstDown()
        val from = start.toPx()
        val span = (size.width - from - end.toPx()).coerceAtLeast(1f)
        change(((down.position.x - from) / span).coerceIn(0f, 1f))
        while (true) {
            val ch = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
            if (!ch.pressed) break
            change(((ch.position.x - from) / span).coerceIn(0f, 1f))
            ch.consume()
        }
    }
}

/** The colour bar: dark through the hues to white, a capsule of the guide's colour on it. */
@Composable
private fun BoxScope.HueBar(g: GuideInfo, onChange: (Float) -> Unit) {
    val change by rememberUpdatedState(onChange)
    val colour = Color(g.color.getOrElse(0) { 0f }, g.color.getOrElse(1) { 0f }, g.color.getOrElse(2) { 0f })
    Box(
        Modifier.matchParentSize().slide(GuideSize.HueStart, GuideSize.HueEnd) { change(it) }.drawBehind {
            val y = GuideSize.HueMid.toPx()
            val from = GuideSize.HueStart.toPx()
            val to = size.width - GuideSize.HueEnd.toPx()
            val h = GuideSize.HueHeight.toPx()
            drawRoundRect(Brush.horizontalGradient(HUES, from, to), Offset(from, y - h / 2f), Size(to - from, h), CornerRadius(h / 2f))
            val thumb = Size(GuideSize.ThumbWidth.toPx(), GuideSize.ThumbHeight.toPx())
            val x = from + (to - from - thumb.width) * g.hue.coerceIn(0f, 1f)
            drawRoundRect(Color.Black.copy(alpha = 0.25f), Offset(x, y - thumb.height / 2f + 0.5.dp.toPx()), thumb, CornerRadius(thumb.height / 2f))
            drawRoundRect(colour, Offset(x, y - thumb.height / 2f), thumb, CornerRadius(thumb.height / 2f))
        },
    )
}

/** A slider row: its name at the left, its value (in a pill for the grid's size) at the right, the track under them. */
@Composable
private fun BoxScope.GuideSlider(name: String, value: Float, text: String, k: CardColors, pill: Boolean = false, onChange: (Float) -> Unit) {
    val accent = LocalPocketColors.current.accent
    val change by rememberUpdatedState(onChange)
    Box(Modifier.matchParentSize().slide(GuideSize.TrackStart, GuideSize.TrackEnd) { change(it) })
    Text(name, Modifier.offset(GuideSize.LabelX, GuideSize.LabelMid - 12.dp), color = k.label, fontSize = 17.sp, maxLines = 1)
    if (pill) {
        Box(
            Modifier.align(Alignment.TopEnd).offset(x = -GuideSize.PillEnd, y = GuideSize.PillTop).height(GuideSize.PillHeight).clip(CircleShape).background(k.pill)
                .padding(horizontal = GuideSize.PillPad),
            contentAlignment = Alignment.Center,
        ) {
            Text(text, color = k.ink, fontSize = 16.sp, maxLines = 1)
        }
    } else {
        Text(text, Modifier.align(Alignment.TopEnd).offset(x = -GuideSize.ValueEnd, y = GuideSize.LabelMid - 12.dp), color = k.ink, fontSize = 16.sp, maxLines = 1)
    }
    Box(
        Modifier.matchParentSize().drawBehind {
            val y = GuideSize.TrackMid.toPx()
            val from = GuideSize.TrackStart.toPx()
            val to = size.width - GuideSize.TrackEnd.toPx()
            val h = GuideSize.TrackHeight.toPx()
            val thumb = Size(GuideSize.ThumbWidth.toPx(), GuideSize.ThumbHeight.toPx())
            val x = from + (to - from - thumb.width) * value.coerceIn(0f, 1f)
            drawRoundRect(k.track, Offset(from, y - h / 2f), Size(to - from, h), CornerRadius(h / 2f))
            drawRoundRect(accent, Offset(from, y - h / 2f), Size(x + thumb.width / 2f - from, h), CornerRadius(h / 2f))
            drawRoundRect(Color.Black.copy(alpha = 0.25f), Offset(x - 0.5.dp.toPx(), y - thumb.height / 2f), thumb, CornerRadius(thumb.height / 2f))
            drawRoundRect(accent, Offset(x, y - thumb.height / 2f), thumb, CornerRadius(thumb.height / 2f))
        },
    )
}

/** A switch's row: its name and the switch. */
@Composable
private fun BoxScope.GuideSwitch(name: String, on: Boolean, k: CardColors, onChange: (Boolean) -> Unit) {
    Text(name, Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = k.ink, fontSize = 17.sp, maxLines = 1)
    Box(Modifier.align(Alignment.CenterEnd).padding(end = GuideSize.SwitchEnd)) { PocketSwitch(on, onChange) }
}

/** Symmetry's type, opening Type of Symmetry: its name over a grey capsule, a chevron under its end. */
@Composable
private fun BoxScope.SymmetryTypeRow(t: SymmetryType, k: CardColors, onOpen: () -> Unit) {
    Box(Modifier.matchParentSize().clickable(onClick = onOpen))
    Box(
        Modifier.offset(y = GuideSize.CapsuleTop).padding(horizontal = GuideSize.LineInset).fillMaxWidth().height(GuideSize.CapsuleHeight)
            .clip(CircleShape).background(k.capsule),
    )
    Box(Modifier.offset(y = GuideSize.CapsuleTop - 5.dp).fillMaxWidth().height(GuideSize.CapsuleHeight + 10.dp), contentAlignment = Alignment.Center) {
        Text(symmetryText(t), color = k.glyph, fontSize = 17.sp, maxLines = 1)
    }
    Icon(PcIcons.ChevronRight, null, Modifier.offset(stretched(GuideSize.ChevronX, LocalWidthExtra.current) - 5.dp, GuideSize.ChevronTop - 2.dp).size(20.dp), tint = k.glyph)
}

/** Type of Symmetry's header: Back at the left, its title in the middle. */
@Composable
private fun BoxScope.SymmetryTypeHeader(k: CardColors, onBack: () -> Unit) {
    Box(
        Modifier.offset(x = GuideSize.BackX).size(CardSize.HeadButton).clip(CircleShape).background(k.headCancel).clickable(onClick = onBack),
        contentAlignment = Alignment.Center,
    ) {
        Icon(PcIcons.ChevronLeft, "Back", Modifier.size(22.dp), tint = k.cross)
    }
    Text("Type of Symmetry", Modifier.align(Alignment.Center), color = k.ink, fontSize = 21.sp, fontWeight = FontWeight.Bold, maxLines = 1)
}

/** Type of Symmetry: Vertical, Horizontal, Quadrant and Radial, the chosen one ticked. */
@Composable
private fun SymmetryTypes(vm: PocketViewModel, g: GuideInfo, k: CardColors, f: CardFrame) {
    val c = LocalPocketColors.current
    Column(
        Modifier.offset(GuideSize.RowsInset, GuideSize.TypeRowsTop).width(f.width - GuideSize.RowsInset * 2).clip(RoundedCornerShape(GuideSize.RowsCorner)).background(k.guideGroup),
    ) {
        SYMMETRY_TYPES.forEachIndexed { i, (t, name) ->
            if (i > 0) Box(Modifier.padding(start = GuideSize.LineInset).fillMaxWidth().height(GuideSize.Line).background(k.line))
            Box(Modifier.fillMaxWidth().height(GuideSize.TypeRow).clickable { vm.changeGuide { s -> s.setGuideSymmetry(t, g.rotational) } }) {
                Text(name, Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = k.ink, fontSize = 17.sp, maxLines = 1)
                if (t == g.symmetry) Icon(PcIcons.Tick, null, Modifier.align(Alignment.CenterEnd).padding(end = GuideSize.TickEnd).size(15.dp), tint = c.accent)
            }
        }
    }
}
