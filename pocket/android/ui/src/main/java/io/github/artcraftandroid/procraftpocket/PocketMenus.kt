package io.github.artcraftandroid.procraftpocket

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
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

/** A menu's row: its name, its glyph (none in the plain menus), red when it deletes. */
data class MenuItem(val label: String, val icon: ImageVector? = null, val danger: Boolean = false, val act: () -> Unit)

/**
 * A menu open over the screen: its rows in sections (a gap with a line between them), where it
 * stands. The glass kind (rows with glyphs, 254 wide) opens from a button; the plain kind (names
 * only, 196 wide) from a row of a list.
 */
data class MenuShown(val sections: List<List<MenuItem>>, val x: Dp, val y: Dp, val plain: Boolean = false)

/** An alert's words and its two capsules: Cancel, then the act (red when it deletes). */
data class AlertShown(val title: String, val message: String, val act: String, val danger: Boolean = true, val onAct: () -> Unit)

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
    val PlainWidth = 196.dp
    val PlainRow = 38.dp
    val PlainRowWidth = 180.dp

    /** Kept off the screen's sides and bottom. */
    val Margin = 16.dp
    val BottomMargin = 8.dp

    /** The alert: a card 320 × 273 at x 35, its capsules 288 × 49 at x 51, 60 apart. */
    val AlertWidth = 320.dp
    val AlertHeight = 273.dp
    val AlertCorner = 34.dp
    val AlertTitleSize = 22f
    val AlertTitleBaseline = 45.dp
    val AlertMessageTop = 63.dp
    val AlertMessageWidth = 238.dp
    val AlertMessageSize = 15f
    val AlertButtonWidth = 288.dp
    val AlertButtonHeight = 49.dp
    val AlertButtonsTop = 149.dp
    val AlertButtonPitch = 60.dp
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
private data class MenuColors(val fill: Color, val line: Color, val ink: Color, val danger: Color, val dim: Color, val card: Color, val rim: Color, val cancel: Color, val alertDanger: Color)

@Composable
private fun menuColors(): MenuColors {
    val c = LocalPocketColors.current
    return MenuColors(
        fill = c.popup, line = c.track, ink = c.title, danger = c.danger, dim = Color(0x99000000),
        card = if (c.light) Color(0xFFE3E3E3) else Color(0xFF2C2C2E), rim = if (c.light) Color(0xFFFEFEFE) else Color(0xFF3A3A3C),
        cancel = if (c.light) Color(0xFFD7D7D7) else Color(0xFF48484A), alertDanger = Color(0xFFFF0202),
    )
}

/** The menu over everything: a tap on a row does it and closes the menu; a tap outside closes it. */
@Composable
fun MenuLayer(menu: MenuShown, close: () -> Unit) {
    val k = menuColors()
    Box(Modifier.fillMaxSize().pointerInput(menu) { detectTapGestures { close() } }) {
        val shape = RoundedCornerShape(MenuSize.Corner)
        val inset = if (!menu.plain && menu.sections.sumOf { it.size } == 1) MenuSize.GlassLoneInset else MenuSize.GlassInset
        Column(
            Modifier.offset(menu.x, menu.y).width(if (menu.plain) MenuSize.PlainWidth else MenuSize.GlassWidth).shadow(14.dp, shape).clip(shape)
                .background(k.fill).pointerInput(Unit) { detectTapGestures { } }.padding(horizontal = MenuSize.GlassInset, vertical = inset),
        ) {
            menu.sections.filter { it.isNotEmpty() }.forEachIndexed { i, section ->
                if (i > 0) Box(Modifier.fillMaxWidth().height(MenuSize.SectionGap), contentAlignment = Alignment.Center) {
                    Box(Modifier.fillMaxWidth().padding(horizontal = 8.dp).height(1.dp).background(k.line))
                }
                for (item in section) {
                    Row(
                        Modifier.width(if (menu.plain) MenuSize.PlainRowWidth else MenuSize.GlassRowWidth)
                            .height(if (menu.plain) MenuSize.PlainRow else MenuSize.GlassRow).clip(RoundedCornerShape(10.dp))
                            .clickable { close(); item.act() },
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        val ink = if (item.danger) k.danger else k.ink
                        if (menu.plain) {
                            Spacer(Modifier.width(12.dp))
                        } else {
                            Spacer(Modifier.width(2.dp))
                            Box(Modifier.size(MenuSize.IconBox), contentAlignment = Alignment.Center) {
                                item.icon?.let { Icon(it, null, Modifier.size(24.dp), tint = ink) }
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
    Box(Modifier.fillMaxSize().background(k.dim).pointerInput(alert) { detectTapGestures { } }, contentAlignment = Alignment.Center) {
        val shape = RoundedCornerShape(s.AlertCorner)
        Box(Modifier.size(s.AlertWidth, s.AlertHeight).clip(shape).background(k.card).border(1.dp, k.rim, shape)) {
            Text(
                alert.title, Modifier.fillMaxWidth().offset(y = s.AlertTitleBaseline - 21.dp), color = k.ink, fontSize = s.AlertTitleSize.sp,
                fontWeight = FontWeight.Bold, textAlign = TextAlign.Center, maxLines = 1,
            )
            Text(
                alert.message, Modifier.offset((s.AlertWidth - s.AlertMessageWidth) / 2, s.AlertMessageTop).width(s.AlertMessageWidth),
                color = k.ink, fontSize = s.AlertMessageSize.sp, lineHeight = 20.sp, textAlign = TextAlign.Center,
            )
            val x = (s.AlertWidth - s.AlertButtonWidth) / 2
            AlertCapsule("Cancel", k.cancel, k.ink, x, s.AlertButtonsTop) { close() }
            AlertCapsule(alert.act, if (alert.danger) k.alertDanger else LocalPocketColors.current.accent, Color.White, x, s.AlertButtonsTop + s.AlertButtonPitch) {
                close()
                alert.onAct()
            }
        }
    }
}

@Composable
private fun AlertCapsule(label: String, fill: Color, ink: Color, x: Dp, y: Dp, onClick: () -> Unit) {
    Box(
        Modifier.offset(x, y).size(MenuSize.AlertButtonWidth, MenuSize.AlertButtonHeight).clip(CircleShape).background(fill).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, color = ink, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
    }
}
