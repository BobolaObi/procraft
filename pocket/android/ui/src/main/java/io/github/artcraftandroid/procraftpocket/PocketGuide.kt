package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.localized
import io.github.artcraftandroid.procraft.tr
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
import io.github.artcraftandroid.procraft.core.GuideUnit
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.statusBars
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

/** A tap on a guide handle: a perspective guide's point (its place) or the others' centre (null), at window pixel ([x], [y]). */
data class GuideNode(val point: Int?, val x: Float, val y: Float)

/** A key of the grid size's keypad. */
sealed class GuideKey {
    data class Digit(val d: Int) : GuideKey()
    object Back : GuideKey()
    data class Measure(val unit: GuideUnit) : GuideKey()
    object Done : GuideKey()
}

/**
 * The popover over a tapped handle, as measured: a bubble of 36-tall rows (Reset 67 wide; a
 * point's Delete and Select 72), its arrow 9 tall on an 18 base, its tip on the handle's top (1
 * over a grid handle's middle, 3.5 over a point's); words 15.5, centred.
 */
object GuidePopSize {
    val Row = 36.dp
    val ResetWidth = 67.dp
    val PointWidth = 72.dp
    val Arrow = 9.dp
    val ArrowBase = 18.dp
    val Corner = 10.dp
    val TipOverHandle = 1.dp
    val TipOverPoint = 3.5.dp
    val Margin = 8.dp
}

/** The popover's top left for a handle at ([x], [y]) with [rows] rows [width] wide, kept on a [screenWidth]-wide screen. */
fun guidePopOrigin(x: Dp, y: Dp, rows: Int, width: Dp, screenWidth: Dp, point: Boolean): Pair<Dp, Dp> {
    val p = GuidePopSize
    val tip = y - if (point) p.TipOverPoint else p.TipOverHandle
    val left = (x - width / 2).coerceIn(p.Margin, (screenWidth - p.Margin - width).coerceAtLeast(p.Margin))
    return left to tip - p.Arrow - p.Row * rows
}

/**
 * The grid size's keypad, as measured: a panel 334.5 tall at the screen's foot; keys 58 × 69, 3
 * apart, from 44 in and 7.5 down: the units (MM, CM, IN, PX) down the first column, 7 8 9 / 4 5 6 /
 * 1 2 3 and a 180-wide 0, then Backspace over a 213-tall Done; corners 8. A wider phone keeps it
 * as measured, in the middle.
 */
object GuideKeypadSize {
    val Panel = 334.5.dp
    val KeysTop = 7.5.dp
    val Margin = 44.dp
    val Key = 58.dp
    val KeyHeight = 69.dp
    val Gap = 3.dp
    val Corner = 8.dp
    val Zero = 180.dp
    val DoneHeight = 213.dp
    /** The card stands this far under the safe area's top while the keypad is up (its full height). */
    val CardTop = 5.8.dp
}

/**
 * The Drawing Guide's colours on the dark interface, as measured (dg1-dg8): the handles' popovers
 * an opaque dark bubble with white words; the picked grid size and the chosen unit blue; the
 * keypad's near-black panel, dark unit keys, Backspace and Done, lighter digit keys, grey words;
 * the card pulled up with its rows and the grid size's pill dark grey, its words white.
 */
object GuideDark {
    /** The popovers' bubble: #2E2E2E-#313131 as read, the same over the white canvas (it takes no tint). */
    val Pop = Color(0xFF2F2F2F)
    val PopInk = Color(0xFFFEFEFE)
    /** The picked grid size's pill and the chosen unit's key. */
    val Picked = Color(0xFF0075FD)
    val Panel = Color(0xFF1A1A1B)
    /** The unit keys, Backspace and Done. */
    val Key = Color(0xFF2A2A2B)
    val Digit = Color(0xFF515052)
    /** The keys' words and digits and Backspace's glyph (the chosen unit's word stays #E5E5E5). */
    val KeyInk = Color(0xFFA9A9A9)
    /** The pulled-up card's rows (#2C2C2D or near it). */
    val Group = Color(0xFF2C2C2D)
    /** The grid size's pill at rest (g003: #292929, a shade under its row) and its value. */
    val Pill = Color(0xFF292929)
    val PillInk = Color(0xFFF3F3F3)
    /** The card's title, Cancel's cross and the kinds' glyphs. */
    val Ink = Color(0xFFFFFFFF)
    /** Done's disc: about #0A8BFD, as on the light card. */
    val Done = Color(0xFF0A8BFD)
}

/** The Drawing Guide's card colours: [base] as it is on the light interface; on the dark one its rows, pill, words and Done as measured ([GuideDark]). */
fun guideCardColors(base: CardColors, light: Boolean): CardColors =
    if (light) base else base.copy(guideGroup = GuideDark.Group, pill = GuideDark.Pill, title = GuideDark.Ink, cross = GuideDark.Ink, glyph = GuideDark.Ink, done = GuideDark.Done)

/** A keypad key's left for column [col] (0-4), from the 390-pt panel's left. */
fun keypadX(col: Int): Dp = GuideKeypadSize.Margin + (GuideKeypadSize.Key + GuideKeypadSize.Gap) * col

/** A keypad key's top for row [row] (0-3), from the panel's top. */
fun keypadY(row: Int): Dp = GuideKeypadSize.KeysTop + (GuideKeypadSize.KeyHeight + GuideKeypadSize.Gap) * row

/** The units down the keypad's first column, as they read. */
val GUIDE_UNITS = listOf(GuideUnit.MILLIMETERS to "MM", GuideUnit.CENTIMETERS to "CM", GuideUnit.INCHES to "IN", GuideUnit.PIXELS to "PX")

/** The kinds, in the track's order: 2D grid, isometric, perspective, symmetry. */
val GUIDE_KINDS = listOf(GuideType.GRID, GuideType.ISOMETRIC, GuideType.PERSPECTIVE, GuideType.SYMMETRY)

/** The types of symmetry and their names. */
val SYMMETRY_TYPES by localized { listOf(SymmetryType.VERTICAL to tr("Vertical"), SymmetryType.HORIZONTAL to tr("Horizontal"), SymmetryType.QUADRANT to tr("Quadrant"), SymmetryType.RADIAL to tr("Radial")) }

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
fun symmetryText(t: SymmetryType): String =
    tr("Symmetry: {0}", SYMMETRY_TYPES.firstOrNull { it.first == t }?.second ?: tr("Vertical"))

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
    val k = guideCardColors(cardColors(), LocalPocketColors.current.light)
    when {
        vm.symmetryTypeOpen -> {
            val f = cardFrame(maxWidth, maxHeight - footButtons(), CardSize.SymmetryHeight)
            ToolCard(k, f, { if (!it) vm.symmetryTypeOpen = false }, { SymmetryTypeHeader(k) { vm.symmetryTypeOpen = false } }) {
                SymmetryTypes(vm, g, k, f)
            }
        }
        vm.guideTall || vm.guideKeypad -> {
            // with the keypad up the card stands at its full height
            val safeTop = androidx.compose.foundation.layout.WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
            val tall = if (vm.guideKeypad) maxHeight - footButtons() - CardSize.Bottom - safeTop - GuideKeypadSize.CardTop else CardSize.GuideHeight
            val f = cardFrame(maxWidth, maxHeight - footButtons(), tall)
            ToolCard(k, f, { vm.guideTall = it }, { CardHeader(tr("Drawing Guide"), k, f) { vm.closeGuideEditor(it) } }, vm::editorLetGo) {
                GuideKinds(vm, g, k, f)
                GuideRows(vm, g, k, f)
            }
        }
        else -> CardBar(tr("Drawing Guide"), k, cardBarFrame(maxWidth, maxHeight - footButtons()), { vm.guideTall = it }) { vm.closeGuideEditor(it) }
    }
    if (vm.guideKeypad) GuideKeypad(vm, g)
    GuideNodePopover(vm, g)
}

/** What Back closes in the Drawing Guide's editor. */
enum class GuideBack { Popover, Keypad, Editor }

/**
 * What Back closes in the Drawing Guide's editor, the innermost first: a handle's [popover], then
 * the grid size's [keypad] (what was typed kept), then the editor itself (its changes dropped).
 */
fun guideBack(popover: Boolean, keypad: Boolean): GuideBack = when {
    popover -> GuideBack.Popover
    keypad -> GuideBack.Keypad
    else -> GuideBack.Editor
}

fun PocketViewModel.resetGuidePlace() {
    changeGuide { it.resetGuidePlace() }
    guideNode = null
}

fun PocketViewModel.deleteVanishingPoint(i: Int) {
    changeGuide { it.removeVanishingPoint(i.toUInt()) }
    guideNode = null
}

/** Where a tapped handle is (window pixels): the point tapped, or the nearer of the centre and the turn handle. */
fun guideNodeAt(g: GuideInfo, n: GuideNode): Offset? {
    n.point?.let { i -> return if (g.vanishing.size >= i * 2 + 2) Offset(g.vanishing[i * 2], g.vanishing[i * 2 + 1]) else null }
    val centre = if (g.centre.size >= 2) Offset(g.centre[0], g.centre[1]) else null
    val turn = if (g.handle.size >= 2) Offset(g.handle[0], g.handle[1]) else null
    val at = Offset(n.x, n.y)
    return listOfNotNull(centre, turn).minByOrNull { (it - at).getDistance() }
}

/** The popover over a tapped handle (Reset; a point's Delete and Select); a tap anywhere else closes it. */
@Composable
private fun BoxWithConstraintsScope.GuideNodePopover(vm: PocketViewModel, g: GuideInfo) {
    val n = vm.guideNode ?: return
    val c = LocalPocketColors.current
    val density = LocalDensity.current.density
    val at = guideNodeAt(g, n) ?: return
    val point = n.point
    val items: List<Pair<String, () -> Unit>> = if (point != null) listOf(tr("Delete") to { vm.deleteVanishingPoint(point) }, tr("Select") to { vm.guideNode = null }) else listOf(tr("Reset") to { vm.resetGuidePlace() })
    val p = GuidePopSize
    val w = if (point != null) p.PointWidth else p.ResetWidth
    val hx = (at.x / density).dp
    val (left, top) = guidePopOrigin(hx, (at.y / density).dp, items.size, w, maxWidth, point != null)
    val fill = if (c.light) Color(0xFFF0F0F0) else GuideDark.Pop
    Box(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { vm.guideNode = null } })
    Canvas(Modifier.offset(left, top).size(w, p.Row * items.size + p.Arrow)) {
        val body = p.Row.toPx() * items.size
        val ax = ((hx - left).toPx()).coerceIn(p.Corner.toPx() + p.ArrowBase.toPx() / 2f, size.width - p.Corner.toPx() - p.ArrowBase.toPx() / 2f)
        val path = androidx.compose.ui.graphics.Path().apply {
            addRoundRect(androidx.compose.ui.geometry.RoundRect(0f, 0f, size.width, body, CornerRadius(p.Corner.toPx())))
            moveTo(ax - p.ArrowBase.toPx() / 2f, body - 0.5f)
            lineTo(ax, size.height)
            lineTo(ax + p.ArrowBase.toPx() / 2f, body - 0.5f)
            close()
        }
        drawPath(path, Color.Black.copy(alpha = 0.08f), style = androidx.compose.ui.graphics.drawscope.Stroke(2.dp.toPx()))
        drawPath(path, fill)
    }
    Column(Modifier.offset(left, top).width(w)) {
        items.forEach { (label, act) ->
            Box(Modifier.fillMaxWidth().height(p.Row).clickable(onClick = act), contentAlignment = Alignment.Center) {
                Text(label, color = if (c.light) Color.Black else GuideDark.PopInk, fontSize = 15.5.sp, maxLines = 1)
            }
        }
    }
}

/** The grid size's keypad at the screen's foot: the units, the digits, Backspace and Done. */
@Composable
private fun BoxWithConstraintsScope.GuideKeypad(vm: PocketViewModel, g: GuideInfo) {
    val c = LocalPocketColors.current
    val s = GuideKeypadSize
    val light = c.light
    val panel = if (light) Color(0xFFD4D7DE) else GuideDark.Panel
    val grey = if (light) Color(0xFFABB1BB) else GuideDark.Key
    val chosen = if (light) Color(0xFF818B96) else GuideDark.Picked
    val digit = if (light) Color(0xFFFEFEFE) else GuideDark.Digit
    val ink = if (light) Color(0xFF3C3C3C) else GuideDark.KeyInk
    val top = maxHeight - footButtons() - s.Panel
    val x0 = ((maxWidth - PocketSize.ReferenceWidth) / 2).coerceAtLeast(0.dp)
    Box(Modifier.offset(y = top).fillMaxWidth().height(maxHeight - top).background(panel).pointerInput(Unit) { detectTapGestures { } }) {
        @Composable
        fun key(col: Int, row: Int, width: Dp, height: Dp, fill: Color, onTap: () -> Unit, content: @Composable () -> Unit) {
            Box(
                Modifier.offset(x0 + keypadX(col), keypadY(row)).size(width, height).clip(SmoothCornerShape(s.Corner)).background(fill).clickable(onClick = onTap),
                contentAlignment = Alignment.Center,
            ) { content() }
        }
        GUIDE_UNITS.forEachIndexed { r, (unit, label) ->
            val on = g.unit == unit
            key(0, r, s.Key, s.KeyHeight, if (on) chosen else grey, { vm.guideKey(GuideKey.Measure(unit)) }) {
                Text(label, color = if (on) Color(0xFFE5E5E5) else ink, fontSize = 17.sp, maxLines = 1)
            }
        }
        listOf(7, 8, 9, 4, 5, 6, 1, 2, 3).forEachIndexed { i, d ->
            key(1 + i % 3, i / 3, s.Key, s.KeyHeight, digit, { vm.guideKey(GuideKey.Digit(d)) }) { Text("$d", color = ink, fontSize = 24.sp, maxLines = 1) }
        }
        key(1, 3, s.Zero, s.KeyHeight, digit, { vm.guideKey(GuideKey.Digit(0)) }) { Text("0", color = ink, fontSize = 24.sp, maxLines = 1) }
        key(4, 0, s.Key, s.KeyHeight, grey, { vm.guideKey(GuideKey.Back) }) { Icon(PcIcons.HexBackspace, tr("Backspace"), Modifier.size(26.dp), tint = ink) }
        key(4, 1, s.Key, s.DoneHeight, grey, { vm.guideKey(GuideKey.Done) }) { Text(tr("Done"), color = ink, fontSize = 16.sp, maxLines = 1) }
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
    GuideType.ISOMETRIC -> tr("Iso")
    GuideType.PERSPECTIVE -> tr("Perspective")
    GuideType.SYMMETRY -> tr("Symmetry")
}

/** The kind's rows in their card, scrolling when they don't fit. */
@Composable
private fun GuideRows(vm: PocketViewModel, g: GuideInfo, k: CardColors, f: CardFrame) {
    val rows = guideRows(g.kind)
    val width = f.width - GuideSize.RowsInset * 2
    Column(
        Modifier.offset(GuideSize.RowsInset, GuideSize.RowsTop).width(width).height(guideRowsHeight(f))
            .clip(SmoothCornerShape(GuideSize.RowsCorner)).background(k.guideGroup).verticalScroll(rememberScrollState()),
    ) {
        rows.forEachIndexed { i, row ->
            Box(Modifier.fillMaxWidth().height(GuideSize.RowPitch)) {
                if (i > 0) Box(Modifier.padding(horizontal = GuideSize.LineInset).fillMaxWidth().height(GuideSize.Line).background(k.line))
                when (row) {
                    GuideRow.Colour -> HueBar(g) { vm.changeGuide { s -> s.setGuideLook(g.opacity, g.thickness, g.size, it) } }
                    GuideRow.Opacity -> GuideSlider(tr("Opacity"), g.opacity, percentText(g.opacity), k) { vm.changeGuide { s -> s.setGuideLook(it, g.thickness, g.size, g.hue) } }
                    GuideRow.Thickness -> GuideSlider(tr("Thickness"), g.thickness, percentText(g.thickness), k) { vm.changeGuide { s -> s.setGuideLook(g.opacity, it, g.size, g.hue) } }
                    GuideRow.GridSize -> GuideSlider(tr("Grid size"), g.sizeSlider, g.sizeLabel, k, pill = true, picked = vm.guideKeypad && vm.guideKeypadFresh, onPill = { vm.openGuideKeypad() }) { vm.changeGuide { s -> s.setGuideSizeSlider(it) } }
                    GuideRow.Rotational -> GuideSwitch(tr("Rotational Symmetry"), g.rotational, k) { vm.changeGuide { s -> s.setGuideSymmetry(g.symmetry, it) } }
                    GuideRow.Assisted -> GuideSwitch(tr("Assisted Drawing"), g.assisted, k) { vm.changeGuide { s -> s.setGuideAssisted(it) } }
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
private fun BoxScope.GuideSlider(name: String, value: Float, text: String, k: CardColors, pill: Boolean = false, picked: Boolean = false, onPill: () -> Unit = {}, onChange: (Float) -> Unit) {
    val accent = LocalPocketColors.current.accent
    val light = LocalPocketColors.current.light
    val change by rememberUpdatedState(onChange)
    Box(Modifier.matchParentSize().slide(GuideSize.TrackStart, GuideSize.TrackEnd) { change(it) })
    Text(name, Modifier.offset(GuideSize.LabelX, GuideSize.LabelMid - 12.dp), color = k.label, fontSize = 17.sp, maxLines = 1)
    if (pill) {
        Box(
            Modifier.align(Alignment.TopEnd).offset(x = -GuideSize.PillEnd, y = GuideSize.PillTop).height(GuideSize.PillHeight).clip(CircleShape).background(if (!picked) k.pill else if (light) accent else GuideDark.Picked)
                .clickable(onClick = onPill).padding(horizontal = GuideSize.PillPad),
            contentAlignment = Alignment.Center,
        ) {
            // tapped, the value is picked (blue) until the first key replaces it
            Text(text, color = if (picked) Color.White else if (light) k.ink else GuideDark.PillInk, fontSize = 16.sp, maxLines = 1)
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
    Box(Modifier.align(Alignment.CenterEnd).padding(end = GuideSize.SwitchEnd)) { PocketSwitch(on, onChange = onChange) }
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
        Icon(PcIcons.ChevronLeft, tr("Back"), Modifier.size(22.dp), tint = k.cross)
    }
    Text(tr("Type of Symmetry"), Modifier.align(Alignment.Center), color = k.ink, fontSize = 21.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1)
}

/** Type of Symmetry: Vertical, Horizontal, Quadrant and Radial, the chosen one ticked. */
@Composable
private fun SymmetryTypes(vm: PocketViewModel, g: GuideInfo, k: CardColors, f: CardFrame) {
    val c = LocalPocketColors.current
    Column(
        Modifier.offset(GuideSize.RowsInset, GuideSize.TypeRowsTop).width(f.width - GuideSize.RowsInset * 2).clip(SmoothCornerShape(GuideSize.RowsCorner)).background(k.guideGroup),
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
