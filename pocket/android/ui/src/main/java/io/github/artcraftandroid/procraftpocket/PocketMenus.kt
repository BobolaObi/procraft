package io.github.artcraftandroid.procraftpocket

import androidx.compose.foundation.Canvas
import io.github.artcraftandroid.procraft.tr
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.PluginBadge
import io.github.artcraftandroid.procraft.ui.PcIcons
import io.github.artcraftandroid.procraft.ui.badgeDrawing

/**
 * A menu's row: its name, its glyph (none in the plain menus) or a plugin's [badge] in the glyph's place (a kind of
 * layer's in Layers' +), red when it deletes.
 */
data class MenuItem(val label: String, val icon: ImageVector? = null, val danger: Boolean = false, val badge: PluginBadge? = null, val chosen: Boolean = false, val act: () -> Unit)

/**
 * A menu open over the screen: its rows in sections (a gap with a line between them), where it
 * stands. The glass kind (rows with glyphs, 254 wide) opens from a button; the plain kind (names
 * only, 196 wide) from a row of a list.
 */
data class MenuShown(val sections: List<List<MenuItem>>, val x: Dp, val y: Dp, val plain: Boolean = false)

/**
 * An alert's words and its capsules: Cancel, then the act (red when it deletes). With [other],
 * that choice stands in Cancel's place ([onOther]) and a tap beside the alert closes it with
 * neither. With [middle], a third choice stands between them, blue ([onMiddle]), in a taller card.
 * [icon]: a blue glyph before the title (the trash before a deletion's).
 */
data class AlertShown(
    val title: String,
    val message: String,
    val act: String,
    val danger: Boolean = true,
    val other: String? = null,
    val onOther: () -> Unit = {},
    val icon: ImageVector? = null,
    val middle: String? = null,
    val onMiddle: () -> Unit = {},
    val onAct: () -> Unit,
)

/** An alert's capsules, top to bottom: their words and their tops within the card. */
fun alertChoices(a: AlertShown): List<Pair<String, Dp>> {
    val s = MenuSize
    val top = if (a.middle != null) s.Alert3ButtonsTop else s.AlertButtonsTop
    return listOfNotNull(a.other ?: tr("Cancel"), a.middle, a.act).mapIndexed { i, label -> label to top + s.AlertButtonPitch * i }
}

/** An alert's card height: taller with a third choice. */
fun alertHeight(a: AlertShown): Dp = if (a.middle != null) MenuSize.Alert3Height else MenuSize.AlertHeight

/** The words that ask before a deletion's alert goes: the trash glyph before its title. */
fun deleteAlert(title: String, message: String, onDelete: () -> Unit) = AlertShown(title, message, tr("Delete"), icon = PcIcons.Trash, onAct = onDelete)

/** Paint touched a text layer: Cancel, Rasterize (it takes paint, its words no longer edited) or Edit Text. */
fun rasterizeAlert(rasterize: () -> Unit, edit: () -> Unit) = AlertShown(
    tr("Rasterize text?"), tr("Its text can't be edited afterwards; you can paint on it."), tr("Edit Text"), danger = false,
    icon = PcIcons.TextLayer, middle = tr("Rasterize"), onMiddle = rasterize, onAct = edit,
)

/** A place on the screen, in points: what a menu opens from. */
data class Anchor(val left: Dp, val top: Dp, val right: Dp, val bottom: Dp) {
    val centreY: Dp get() = (top + bottom) / 2
}

/** Where something was last laid out, kept for a tap to open a menu from (not state: nothing draws from it). */
class AnchorBox {
    var at: Anchor? = null
}

/** Keeps where this is laid out in [box]. */
fun Modifier.anchored(box: AnchorBox, density: Density): Modifier = onGloballyPositioned { box.at = anchorOf(it, density) }

/** Where [coordinates] lie on the screen, in points. */
fun anchorOf(coordinates: LayoutCoordinates, density: Density): Anchor {
    val r: Rect = coordinates.boundsInRoot()
    return with(density) { Anchor(r.left.toDp(), r.top.toDp(), r.right.toDp(), r.bottom.toDp()) }
}

/** The menus' and alerts' sizes, as measured on the phone. */
object MenuSize {
    val GlassWidth = 254.dp
    val GlassRow = 40.dp
    val GlassRowWidth = 238.dp
    val GlassInset = 8.dp

    /** A menu of one row stands taller round it. */
    val GlassLoneInset = 13.dp

    /** Between sections: a gap with a line across it. */
    val SectionGap = 23.dp
    val Corner = 20.dp
    val IconBox = 40.dp

    /** A plugin's badge in a glyph's place: the Full interface's menu badge (28.8 × 22.4, its lines 2.4) at the glyphs' 24 across. */
    val BadgeWidth = 24.dp
    val BadgeHeight = 18.67.dp
    val BadgeLine = 2.dp
    val PlainWidth = 196.dp
    val PlainRow = 38.dp
    val PlainRowWidth = 180.dp

    /** Kept off the screen's sides and bottom. */
    val Margin = 16.dp
    val BottomMargin = 8.dp

    /** The alert: a card 320 × 273 at x 35, its capsules 288 × 49 at x 51, 60 apart. */
    val AlertWidth = 320.dp
    val AlertHeight = 273.dp
    /** The eased corner's radius as fitted to the phone's outline. */
    val AlertCorner = 33.66.dp
    val AlertTitleSize = 22f
    val AlertTitleBaseline = 45.dp
    val AlertMessageTop = 63.dp
    val AlertMessageWidth = 238.dp
    val AlertMessageSize = 15f
    val AlertButtonWidth = 288.dp
    val AlertButtonHeight = 49.dp
    val AlertButtonsTop = 149.dp
    val AlertButtonPitch = 60.dp
    /** A title's glyph: blue, its ink 21 across (its longer side), 11 before the title, the two centred together. */
    val AlertGlyph = 21.dp
    val AlertGlyphGap = 11.dp
    /** With a third choice (a text layer touched with Paint): the card 353 tall, its capsules 48 tall from 168.7. */
    val Alert3Height = 353.dp
    val Alert3ButtonsTop = 168.7.dp
    val Alert3ButtonHeight = 48.dp
}

/** A glass menu's height: rows 40 tall in sections 23 apart, 8 in at the top and bottom (13 round a lone row). */
fun glassMenuHeight(sections: List<Int>): Dp {
    val rows = sections.sum()
    if (rows == 1) return MenuSize.GlassRow + MenuSize.GlassLoneInset * 2
    return MenuSize.GlassInset * 2 + MenuSize.GlassRow * rows + MenuSize.SectionGap * (sections.count { it > 0 } - 1).coerceAtLeast(0)
}

/** A plain menu's height: rows 38 tall, 8 in at the top and bottom. */
fun plainMenuHeight(rows: Int): Dp = MenuSize.GlassInset * 2 + MenuSize.PlainRow * rows

/**
 * Where a glass menu [height] tall opens from [anchor] (a button): its right side at the button's
 * left, under the button, or over it when it wouldn't fit under on a screen [screenHeight] tall.
 */
fun glassMenuOrigin(anchor: Anchor, height: Dp, screenHeight: Dp): Pair<Dp, Dp> {
    val x = (anchor.left - MenuSize.GlassWidth).coerceAtLeast(MenuSize.Margin)
    val below = anchor.bottom - 1.dp
    val y = if (below + height <= screenHeight - MenuSize.BottomMargin) below else (anchor.top - height).coerceAtLeast(MenuSize.Margin)
    return x to y
}

/** Where a plain menu of [rows] opens from a list's row: at the row's left, its middle at the row's, on the screen. */
fun plainMenuOrigin(rowLeft: Dp, rowCentreY: Dp, rows: Int, screenHeight: Dp, safeTop: Dp): Pair<Dp, Dp> {
    val h = plainMenuHeight(rows)
    val y = (rowCentreY - h / 2).coerceAtMost(screenHeight - MenuSize.BottomMargin - h).coerceAtLeast(safeTop)
    return rowLeft to y
}

/** A glass menu opened from a button at [anchor]. */
fun glassMenu(sections: List<List<MenuItem>>, anchor: Anchor, screenHeight: Dp): MenuShown {
    val (x, y) = glassMenuOrigin(anchor, glassMenuHeight(sections.map { it.size }), screenHeight)
    return MenuShown(sections, x, y)
}

/** The menus' and alert's colours: light as measured; dark from the panels' own. */
internal data class MenuColors(
    val fill: Color, val line: Color, val ink: Color, val danger: Color, val dim: Color, val card: Color, val rim: Color, val cancel: Color, val alertDanger: Color,
    val alertInk: Color = ink, val cancelInk: Color = ink,
)

/**
 * The alert on the dark interface, as measured (Delete Palette, p12): the card #222222 with a 1-pt
 * #47-#53 rim, its glyph blue, title and words #C4C4C4; Cancel #252525-#282828 with white words,
 * the act red #FE2D2E with white; the rest dimmed by 70% (a white canvas reads #4B4B4A).
 */
object AlertDark {
    val Card = Color(0xFF222222)
    val Rim = Color(0xFF4D4D4D)
    val Ink = Color(0xFFC4C4C4)
    val Cancel = Color(0xFF272727)
    val CancelInk = Color.White
    val Danger = Color(0xFFFE2D2E)
    val Dim = Color(0xB3000000)
}

@Composable
internal fun menuColors(): MenuColors {
    val c = LocalPocketColors.current
    return MenuColors(
        fill = c.popup, line = c.track, ink = c.title, danger = c.danger, dim = if (c.light) Color(0x99000000) else AlertDark.Dim,
        card = if (c.light) Color(0xFFE3E3E3) else AlertDark.Card, rim = if (c.light) Color(0xFFFEFEFE) else AlertDark.Rim,
        cancel = if (c.light) Color(0xFFD7D7D7) else AlertDark.Cancel, alertDanger = if (c.light) Color(0xFFFF0202) else AlertDark.Danger,
        alertInk = if (c.light) c.title else AlertDark.Ink, cancelInk = if (c.light) c.title else AlertDark.CancelInk,
    )
}

/** How tall a menu opened [y] down a screen [screenHeight] tall may stand: to the screen's foot, its rows scrolling inside (a long one on a turned phone). */
fun menuRoom(screenHeight: Dp, y: Dp): Dp = (screenHeight - y - MenuSize.BottomMargin).coerceAtLeast(MenuSize.PlainRow)

/** A menu's height as its rows and sections make it, unscrolled. */
fun menuHeight(menu: MenuShown): Dp = if (menu.plain) plainMenuHeight(menu.sections.sumOf { it.size }) else glassMenuHeight(menu.sections.map { it.size })

/**
 * Where a menu [height] tall placed at [y] stands on a screen whose room ends at [bottom] (above a phone's buttons): as
 * placed if it ends above that, else raised to end there, though never above [least] (the status bar's foot) nor
 * above where it was placed. The menus are placed by the whole screen, which runs under the buttons (Android 15 on,
 * the app drawn to the edges): a layer's options from a low row ended under them, their last rows out of reach.
 */
fun menuTop(y: Dp, height: Dp, bottom: Dp, least: Dp): Dp =
    if (y + height <= bottom - MenuSize.BottomMargin) y else (bottom - MenuSize.BottomMargin - height).coerceAtLeast(minOf(y, least))

/**
 * The menu over everything: a tap on a row does it and closes the menu; a tap outside closes it. It stands above the
 * phone's buttons ([foot]), its rows scrolling when it has less room than they need.
 */
@Composable
fun MenuLayer(menu: MenuShown, foot: Dp = footButtons(), close: () -> Unit) {
    val k = menuColors()
    val safeTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    BoxWithConstraints(Modifier.fillMaxSize().pointerInput(menu) { detectTapGestures { close() } }) {
        val shape = SmoothCornerShape(MenuSize.Corner)
        val inset = if (!menu.plain && menu.sections.sumOf { it.size } == 1) MenuSize.GlassLoneInset else MenuSize.GlassInset
        val room = maxHeight - foot
        val y = menuTop(menu.y, menuHeight(menu), room, safeTop)
        Column(
            Modifier.offset(menu.x, y).width(if (menu.plain) MenuSize.PlainWidth else MenuSize.GlassWidth).heightIn(max = menuRoom(room, y)).shadow(14.dp, shape).clip(shape)
                .background(k.fill).pointerInput(Unit) { detectTapGestures { } }.verticalScroll(remember(menu) { ScrollState(0) }).padding(horizontal = MenuSize.GlassInset, vertical = inset),
        ) {
            menu.sections.filter { it.isNotEmpty() }.forEachIndexed { i, section ->
                if (i > 0) Box(Modifier.fillMaxWidth().height(MenuSize.SectionGap), contentAlignment = Alignment.Center) {
                    Box(Modifier.fillMaxWidth().padding(horizontal = 8.dp).height(1.dp).background(k.line))
                }
                for (item in section) {
                    Row(
                        Modifier.width(if (menu.plain) MenuSize.PlainRowWidth else MenuSize.GlassRowWidth)
                            .height(if (menu.plain) MenuSize.PlainRow else MenuSize.GlassRow).clip(SmoothCornerShape(10.dp))
                            .clickable { close(); item.act() },
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        // the choice that stands now (a plugin's menu) in the accent
                        val ink = if (item.danger) k.danger else if (item.chosen) LocalPocketColors.current.accent else k.ink
                        if (menu.plain) {
                            Spacer(Modifier.width(12.dp))
                        } else {
                            Spacer(Modifier.width(2.dp))
                            Box(Modifier.size(MenuSize.IconBox), contentAlignment = Alignment.Center) {
                                val badge = item.badge
                                if (badge != null) {
                                    Canvas(Modifier.size(MenuSize.BadgeWidth, MenuSize.BadgeHeight)) { badgeDrawing(badge, ink, MenuSize.BadgeLine.toPx()) }
                                } else {
                                    item.icon?.let { Icon(it, null, Modifier.size(24.dp), tint = ink) }
                                }
                            }
                            Spacer(Modifier.width(6.dp))
                        }
                        Text(item.label, color = ink, fontSize = 17.sp, maxLines = 1)
                    }
                }
            }
        }
    }
}

/** An alert over a shade: its title, its words, then Cancel (grey) and the act (red) as capsules. */
@Composable
fun AlertLayer(alert: AlertShown, close: () -> Unit) {
    val k = menuColors()
    val s = MenuSize
    Box(Modifier.fillMaxSize().background(k.dim).pointerInput(alert) { detectTapGestures { if (alert.other != null) close() } }, contentAlignment = Alignment.Center) {
        val shape = SmoothCornerShape(s.AlertCorner)
        Box(Modifier.size(s.AlertWidth, alertHeight(alert)).clip(shape).background(k.card).border(1.dp, k.rim, shape).pointerInput(Unit) { detectTapGestures { } }) {
            Row(Modifier.fillMaxWidth().offset(y = s.AlertTitleBaseline - 21.dp), horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
                alert.icon?.let {
                    // its ink, not its frame, fills the glyph's box
                    val glyph = androidx.compose.runtime.remember(it) { inkOnly(it) }
                    Icon(glyph, null, Modifier.size(s.AlertGlyph), tint = LocalPocketColors.current.accent)
                    Spacer(Modifier.width(s.AlertGlyphGap))
                }
                Text(alert.title, color = k.alertInk, fontSize = s.AlertTitleSize.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, textAlign = TextAlign.Center, maxLines = 1)
            }
            Text(
                alert.message, Modifier.offset((s.AlertWidth - s.AlertMessageWidth) / 2, s.AlertMessageTop).width(s.AlertMessageWidth),
                color = k.alertInk, fontSize = s.AlertMessageSize.sp, lineHeight = 20.sp, textAlign = TextAlign.Center,
            )
            val x = (s.AlertWidth - s.AlertButtonWidth) / 2
            val tall = if (alert.middle != null) s.Alert3ButtonHeight else s.AlertButtonHeight
            val blue = LocalPocketColors.current.accent
            alertChoices(alert).forEachIndexed { i, (label, y) ->
                val last = i == 1 && alert.middle == null || i == 2
                val fill = if (i == 0) k.cancel else if (last && alert.danger) k.alertDanger else blue
                AlertCapsule(label, fill, if (i == 0) k.cancelInk else Color.White, x, y, tall) {
                    close()
                    when {
                        i == 0 -> alert.onOther()
                        last -> alert.onAct()
                        else -> alert.onMiddle()
                    }
                }
            }
        }
    }
}

@Composable
private fun AlertCapsule(label: String, fill: Color, ink: Color, x: Dp, y: Dp, tall: Dp, onClick: () -> Unit) {
    Box(
        Modifier.offset(x, y).size(MenuSize.AlertButtonWidth, tall).clip(CircleShape).background(fill).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, color = ink, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
    }
}

/**
 * Where [icon]'s ink lies in its frame (`[left, top, right, bottom]`, frame units): every point its
 * paths pass through, with their curves' control points (so never less than the ink), each arc
 * followed round; a stroked path's half width beyond. The paths only: a group's own turn or shift
 * is not followed (our glyphs have none). Null when it draws nothing.
 */
fun inkBounds(icon: ImageVector): FloatArray? {
    val box = floatArrayOf(Float.POSITIVE_INFINITY, Float.POSITIVE_INFINITY, Float.NEGATIVE_INFINITY, Float.NEGATIVE_INFINITY)
    fun walk(group: androidx.compose.ui.graphics.vector.VectorGroup) {
        for (node in group) {
            when (node) {
                is androidx.compose.ui.graphics.vector.VectorGroup -> walk(node)
                is androidx.compose.ui.graphics.vector.VectorPath -> {
                    val half = if (node.stroke != null) node.strokeLineWidth / 2f else 0f
                    pathPoints(node.pathData) { x, y ->
                        box[0] = minOf(box[0], x - half)
                        box[1] = minOf(box[1], y - half)
                        box[2] = maxOf(box[2], x + half)
                        box[3] = maxOf(box[3], y + half)
                    }
                }
            }
        }
    }
    walk(icon.root)
    return box.takeIf { it[0] <= it[2] && it[1] <= it[3] }
}

/** [icon] in a frame cut down to its ink ([inkBounds]): fitted to a box, its ink alone fills it. */
fun inkOnly(icon: ImageVector): ImageVector {
    val (l, t, r, b) = inkBounds(icon) ?: return icon
    val (w, h) = (r - l) to (b - t)
    if (w <= 0f || h <= 0f) return icon
    val out = ImageVector.Builder(name = icon.name + " ink", defaultWidth = w.dp, defaultHeight = h.dp, viewportWidth = w, viewportHeight = h)
    out.addGroup(translationX = -l, translationY = -t)
    fun copy(group: androidx.compose.ui.graphics.vector.VectorGroup) {
        for (node in group) {
            when (node) {
                is androidx.compose.ui.graphics.vector.VectorGroup -> {
                    out.addGroup(
                        node.name, node.rotation, node.pivotX, node.pivotY, node.scaleX, node.scaleY,
                        node.translationX, node.translationY, node.clipPathData,
                    )
                    copy(node)
                    out.clearGroup()
                }
                is androidx.compose.ui.graphics.vector.VectorPath -> out.addPath(
                    node.pathData, node.pathFillType, node.name, node.fill, node.fillAlpha, node.stroke, node.strokeAlpha,
                    node.strokeLineWidth, node.strokeLineCap, node.strokeLineJoin, node.strokeLineMiter,
                    node.trimPathStart, node.trimPathEnd, node.trimPathOffset,
                )
            }
        }
    }
    copy(icon.root)
    out.clearGroup()
    return out.build()
}

/** Each point [nodes] pass through or pull towards, absolute, to [at]; an arc's, along it. */
private fun pathPoints(nodes: List<androidx.compose.ui.graphics.vector.PathNode>, at: (Float, Float) -> Unit) {
    var x = 0f
    var y = 0f
    var startX = 0f
    var startY = 0f
    // the last control point, for a smooth curve's reflection (none after a line)
    var pullX = 0f
    var pullY = 0f
    fun goTo(nx: Float, ny: Float) {
        x = nx
        y = ny
        pullX = nx
        pullY = ny
        at(nx, ny)
    }
    fun pull(px: Float, py: Float) {
        at(px, py)
    }
    for (n in nodes) {
        when (n) {
            is androidx.compose.ui.graphics.vector.PathNode.MoveTo -> { goTo(n.x, n.y); startX = x; startY = y }
            is androidx.compose.ui.graphics.vector.PathNode.RelativeMoveTo -> { goTo(x + n.dx, y + n.dy); startX = x; startY = y }
            is androidx.compose.ui.graphics.vector.PathNode.LineTo -> goTo(n.x, n.y)
            is androidx.compose.ui.graphics.vector.PathNode.RelativeLineTo -> goTo(x + n.dx, y + n.dy)
            is androidx.compose.ui.graphics.vector.PathNode.HorizontalTo -> goTo(n.x, y)
            is androidx.compose.ui.graphics.vector.PathNode.RelativeHorizontalTo -> goTo(x + n.dx, y)
            is androidx.compose.ui.graphics.vector.PathNode.VerticalTo -> goTo(x, n.y)
            is androidx.compose.ui.graphics.vector.PathNode.RelativeVerticalTo -> goTo(x, y + n.dy)
            is androidx.compose.ui.graphics.vector.PathNode.CurveTo -> {
                pull(n.x1, n.y1); pull(n.x2, n.y2); goTo(n.x3, n.y3); pullX = n.x2; pullY = n.y2
            }
            is androidx.compose.ui.graphics.vector.PathNode.RelativeCurveTo -> {
                val (x2, y2) = (x + n.dx2) to (y + n.dy2)
                pull(x + n.dx1, y + n.dy1); pull(x2, y2); goTo(x + n.dx3, y + n.dy3); pullX = x2; pullY = y2
            }
            is androidx.compose.ui.graphics.vector.PathNode.ReflectiveCurveTo -> {
                pull(2 * x - pullX, 2 * y - pullY); pull(n.x1, n.y1); goTo(n.x2, n.y2); pullX = n.x1; pullY = n.y1
            }
            is androidx.compose.ui.graphics.vector.PathNode.RelativeReflectiveCurveTo -> {
                val (x1, y1) = (x + n.dx1) to (y + n.dy1)
                pull(2 * x - pullX, 2 * y - pullY); pull(x1, y1); goTo(x + n.dx2, y + n.dy2); pullX = x1; pullY = y1
            }
            is androidx.compose.ui.graphics.vector.PathNode.QuadTo -> { pull(n.x1, n.y1); goTo(n.x2, n.y2); pullX = n.x1; pullY = n.y1 }
            is androidx.compose.ui.graphics.vector.PathNode.RelativeQuadTo -> {
                val (x1, y1) = (x + n.dx1) to (y + n.dy1)
                pull(x1, y1); goTo(x + n.dx2, y + n.dy2); pullX = x1; pullY = y1
            }
            is androidx.compose.ui.graphics.vector.PathNode.ReflectiveQuadTo -> {
                val (x1, y1) = (2 * x - pullX) to (2 * y - pullY)
                pull(x1, y1); goTo(n.x, n.y); pullX = x1; pullY = y1
            }
            is androidx.compose.ui.graphics.vector.PathNode.RelativeReflectiveQuadTo -> {
                val (x1, y1) = (2 * x - pullX) to (2 * y - pullY)
                pull(x1, y1); goTo(x + n.dx, y + n.dy); pullX = x1; pullY = y1
            }
            is androidx.compose.ui.graphics.vector.PathNode.ArcTo -> {
                arcPoints(x, y, n.horizontalEllipseRadius, n.verticalEllipseRadius, n.theta, n.isMoreThanHalf, n.isPositiveArc, n.arcStartX, n.arcStartY, at)
                goTo(n.arcStartX, n.arcStartY)
            }
            is androidx.compose.ui.graphics.vector.PathNode.RelativeArcTo -> {
                val (ex, ey) = (x + n.arcStartDx) to (y + n.arcStartDy)
                arcPoints(x, y, n.horizontalEllipseRadius, n.verticalEllipseRadius, n.theta, n.isMoreThanHalf, n.isPositiveArc, ex, ey, at)
                goTo(ex, ey)
            }
            androidx.compose.ui.graphics.vector.PathNode.Close -> { x = startX; y = startY; pullX = x; pullY = y }
        }
    }
}

/**
 * The points along an SVG arc from ([x0], [y0]) to ([x1], [y1]) on the ellipse [rx] by [ry] turned
 * [degrees], the [large] or small way round, [sweep] clockwise: its centre found from its ends (the
 * radii grown if they can't reach), then 64 steps along it.
 */
private fun arcPoints(
    x0: Float, y0: Float, rx: Float, ry: Float, degrees: Float, large: Boolean, sweep: Boolean, x1: Float, y1: Float,
    at: (Float, Float) -> Unit,
) {
    if (x0 == x1 && y0 == y1) return
    var a = kotlin.math.abs(rx.toDouble())
    var b = kotlin.math.abs(ry.toDouble())
    if (a == 0.0 || b == 0.0) return
    val phi = Math.toRadians(degrees.toDouble())
    val (c, s) = kotlin.math.cos(phi) to kotlin.math.sin(phi)
    val (hx, hy) = ((x0 - x1) / 2.0) to ((y0 - y1) / 2.0)
    val xp = c * hx + s * hy
    val yp = -s * hx + c * hy
    val reach = xp * xp / (a * a) + yp * yp / (b * b)
    if (reach > 1.0) {
        a *= kotlin.math.sqrt(reach)
        b *= kotlin.math.sqrt(reach)
    }
    val num = a * a * b * b - a * a * yp * yp - b * b * xp * xp
    val den = a * a * yp * yp + b * b * xp * xp
    val f = kotlin.math.sqrt(maxOf(0.0, num / den)) * if (large == sweep) -1.0 else 1.0
    val cxp = f * a * yp / b
    val cyp = -f * b * xp / a
    val cx = c * cxp - s * cyp + (x0 + x1) / 2.0
    val cy = s * cxp + c * cyp + (y0 + y1) / 2.0
    fun angle(ux: Double, uy: Double, vx: Double, vy: Double) = kotlin.math.atan2(ux * vy - uy * vx, ux * vx + uy * vy)
    val from = angle(1.0, 0.0, (xp - cxp) / a, (yp - cyp) / b)
    var span = angle((xp - cxp) / a, (yp - cyp) / b, (-xp - cxp) / a, (-yp - cyp) / b)
    if (!sweep && span > 0) span -= 2 * Math.PI else if (sweep && span < 0) span += 2 * Math.PI
    val steps = 64
    for (i in 0..steps) {
        val t = from + span * i / steps
        val (ex, ey) = (a * kotlin.math.cos(t)) to (b * kotlin.math.sin(t))
        at((cx + c * ex - s * ey).toFloat(), (cy + s * ex + c * ey).toFloat())
    }
}
