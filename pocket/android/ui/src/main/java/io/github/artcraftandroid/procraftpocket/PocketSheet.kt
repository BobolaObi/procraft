package io.github.artcraftandroid.procraftpocket

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.tappableElement
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.ui.KnobReach
import io.github.artcraftandroid.procraft.ui.detectKnobTaps
import androidx.compose.ui.unit.sp

/**
 * A sheet from the bottom of the screen at [detent]: floating 8 pt in from the sides with round
 * corners below the top, square at the top. A drag on its grabber moves it between [detents]
 * ([onDetent]); dragged below the lowest, it closes ([onClose]). [dim] lays a shade over the rest,
 * which then closes it at a tap. With [height], it stands that tall whatever its detent.
 * On a turned phone it is a card at the right ([landscapeCard]): [cardWidth] wide, the screen's
 * height or [cardHeight] tall.
 */
@Composable
fun PocketSheet(
    detent: Detent,
    onDetent: (Detent) -> Unit,
    onClose: () -> Unit,
    fill: Color = LocalPocketColors.current.sheet,
    detents: List<Detent> = listOf(Detent.Half, Detent.Full),
    dim: Boolean = false,
    height: Dp? = null,
    cardWidth: Dp = PocketSize.CardWidth,
    cardHeight: Dp? = null,
    content: @Composable ColumnScope.() -> Unit,
) {
    val c = LocalPocketColors.current
    BoxWithConstraints(Modifier.fillMaxSize()) {
        if (dim) Box(Modifier.fillMaxSize().background(c.dim).pointerInput(Unit) { detectTapGestures { onClose() } })
        if (maxWidth > maxHeight) {
            val safeEnd = WindowInsets.safeDrawing.asPaddingValues().calculateEndPadding(LocalLayoutDirection.current)
            val f = landscapeCard(maxWidth, maxHeight, safeEnd, footButtons(), cardWidth, cardHeight)
            val shape = SmoothCornerShape(PocketSize.SheetCorner)
            Column(
                Modifier.offset(f.x, f.y).size(f.width, f.height).shadow(12.dp, shape).clip(shape).background(fill)
                    .pointerInput(Unit) { detectTapGestures { } },
            ) {
                Grabber(detent, detents, onDetent, onClose)
                content()
            }
            return@BoxWithConstraints
        }
        val safeTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
        // a list pushed up in a sheet below its full height takes the sheet up first, as measured
        val raise by rememberUpdatedState { scrollRaisesSheet(detent, detents, -1f).also { if (it) onDetent(Detent.Full) } }
        val raising = androidx.compose.runtime.remember {
            object : androidx.compose.ui.input.nestedscroll.NestedScrollConnection {
                override fun onPreScroll(available: androidx.compose.ui.geometry.Offset, source: androidx.compose.ui.input.nestedscroll.NestedScrollSource): androidx.compose.ui.geometry.Offset {
                    if (source != androidx.compose.ui.input.nestedscroll.NestedScrollSource.UserInput || available.y >= 0f) return androidx.compose.ui.geometry.Offset.Zero
                    // the list keeps still while the sheet goes up
                    return if (raise()) available.copy(x = 0f) else androidx.compose.ui.geometry.Offset.Zero
                }
            }
        }
        val span = sheetSpan(detent, maxHeight, safeTop, footButtons(), height)
        val inset = if (detent == Detent.Full) 0.dp else PocketSize.SheetInset
        val shape = SmoothCornerShape(PocketSize.SheetCorner)
        Column(
            Modifier.offset(y = span.top).padding(horizontal = inset).fillMaxWidth().height(span.foot - span.top)
                .clip(shape).background(fill).pointerInput(Unit) { detectTapGestures { } }.padding(bottom = span.rowsAbove)
                .then(if (scrollRaisesSheet(detent, detents, -1f)) Modifier.nestedScroll(raising) else Modifier),
        ) {
            Grabber(detent, detents, onDetent, onClose)
            content()
        }
    }
}

/** Whether a list pushed [dy] (up: below 0) takes a sheet at [detent] up to its full height first: one that has a full height and isn't there. */
fun scrollRaisesSheet(detent: Detent, detents: List<Detent>, dy: Float): Boolean = dy < 0f && detent != Detent.Full && Detent.Full in detents

/**
 * The bar of buttons a phone keeps at its foot (back, home, recent), which takes touches: what
 * sheets and bars stand on, as on the screen's foot. None with gesture navigation, whose strip
 * only takes swipes from the edge.
 */
@Composable
fun footButtons(): Dp = WindowInsets.tappableElement.asPaddingValues().calculateBottomPadding()

/** Whether the phone is turned on its side (panels then float as cards at the right). */
@Composable
fun turned(): Boolean {
    val conf = LocalConfiguration.current
    return conf.screenWidthDp > conf.screenHeightDp
}

/** A sheet's grabber: the bar at its top, dragged up or down to the next height. */
@Composable
private fun Grabber(detent: Detent, detents: List<Detent>, onDetent: (Detent) -> Unit, onClose: () -> Unit) {
    val c = LocalPocketColors.current
    var dragged = 0f
    Box(
        Modifier.fillMaxWidth().height(25.dp).pointerInput(detent) {
            detectVerticalDragGestures(
                onDragStart = { dragged = 0f },
                onDragEnd = {
                    val i = detents.indexOf(detent)
                    when {
                        dragged < -24f && i < detents.lastIndex -> onDetent(detents[i + 1])
                        dragged > 24f && i > 0 -> onDetent(detents[i - 1])
                        dragged > 24f -> onClose()
                    }
                },
            ) { _, dy -> dragged += dy }
        },
        contentAlignment = Alignment.Center,
    ) {
        Box(Modifier.size(PocketSize.GrabberWidth, PocketSize.GrabberBar).clip(CircleShape).background(c.grabber))
    }
}

/** A sheet's header: its bold title at the left, round buttons at the right. */
@Composable
fun SheetHeader(title: String, onTitle: (() -> Unit)? = null, titleX: Dp = PocketSize.SheetTitleX, titleSize: Dp = PocketSize.SheetTitleSize, buttons: @Composable RowScope.() -> Unit = {}) {
    val c = LocalPocketColors.current
    Row(Modifier.fillMaxWidth().padding(start = titleX, end = 16.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(
            title, Modifier.weight(1f).then(if (onTitle != null) Modifier.clickable(onClick = onTitle) else Modifier),
            color = c.title, fontSize = titleSize.value.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
        Row(horizontalArrangement = Arrangement.spacedBy(7.dp), content = buttons)
    }
}

/** A sheet's round button (Add, More and the like): a 43-pt disc with a glyph. */
@Composable
fun RoundButton(icon: ImageVector, description: String, size: Dp = PocketSize.SheetRoundButton, fill: Color? = null, tint: Color? = null, onClick: () -> Unit) {
    val c = LocalPocketColors.current
    Box(
        Modifier.size(size).clip(CircleShape).background(fill ?: c.roundButton).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, description, Modifier.size(size * 0.6f), tint = tint ?: c.glyph)
    }
}

/** A card of rows, grouped as the phone groups them: 16 pt in, rows 44 pt, rounded. */
@Composable
fun RowGroup(content: @Composable ColumnScope.() -> Unit) {
    val c = LocalPocketColors.current
    Column(Modifier.padding(horizontal = PocketSize.RowInset).padding(bottom = PocketSize.GroupGap).fillMaxWidth().clip(SmoothCornerShape(12.dp)).background(c.row), content = content)
}

/** A section's header over its [RowGroup] (Share Image, Share Layers): bold, a row tall. */
@Composable
fun SectionHeader(name: String) {
    val c = LocalPocketColors.current
    Box(
        Modifier.fillMaxWidth().height(PocketSize.RowHeight).padding(start = PocketSize.RowInset + PocketSize.SectionHeaderX, bottom = PocketSize.SectionHeaderLift),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(name, color = c.title, fontSize = 15.sp, fontWeight = FontWeight.Bold, maxLines = 1)
    }
}

/** A row of a [RowGroup]: its name, and what it shows at the right. */
@Composable
fun GroupRow(name: String, enabled: Boolean = true, onClick: (() -> Unit)? = null, trailing: @Composable RowScope.() -> Unit = {}) {
    val c = LocalPocketColors.current
    Row(
        Modifier.fillMaxWidth().height(PocketSize.RowHeight).then(if (onClick != null && enabled) Modifier.clickable(onClick = onClick) else Modifier)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(name, Modifier.weight(1f), color = if (enabled) c.rowText else c.rowText.copy(alpha = 0.4f), fontSize = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        trailing()
    }
}

/** A row's switch, blue when on ([label]: what a screen reader calls it where nothing beside it does). */
@Composable
fun PocketSwitch(on: Boolean, enabled: Boolean = true, label: String? = null, onChange: (Boolean) -> Unit) {
    val c = LocalPocketColors.current
    Box(
        Modifier.then(if (label != null) Modifier.semantics { contentDescription = label } else Modifier).alpha(if (enabled) 1f else 0.4f).size(PocketSize.SwitchWidth, PocketSize.SwitchHeight).clip(CircleShape).background(if (on) c.accent else c.switchOff)
            .toggleable(on, enabled = enabled, role = Role.Switch, onValueChange = onChange),
        contentAlignment = if (on) Alignment.CenterEnd else Alignment.CenterStart,
    ) {
        Box(Modifier.padding(2.dp).size(PocketSize.SwitchKnobWidth, PocketSize.SwitchKnobHeight).clip(CircleShape).background(Color.White))
    }
}

/** A segmented control: a grey track ([track], else a row's grey), the chosen one a blue capsule with white words. */
@Composable
fun Segmented(options: List<String>, chosen: Int, width: Dp, height: Dp, track: Color? = null, onChoose: (Int) -> Unit) {
    val c = LocalPocketColors.current
    Row(Modifier.size(width, height).clip(CircleShape).background(track ?: c.row).padding(2.dp)) {
        options.forEachIndexed { i, o ->
            Box(
                Modifier.weight(1f).fillMaxSize().clip(CircleShape).background(if (i == chosen) c.accent else Color.Transparent).clickable { onChoose(i) },
                contentAlignment = Alignment.Center,
            ) {
                Text(o, color = if (i == chosen) c.onAccent else c.rowText, fontSize = 13.sp, maxLines = 1)
            }
        }
    }
}

/** A row's value in a grey pill (sizes, profiles). */
@Composable
fun ValuePill(text: String) {
    val c = LocalPocketColors.current
    Box(Modifier.clip(SmoothCornerShape(8.dp)).background(c.pill).padding(horizontal = 8.dp, vertical = 3.dp)) {
        Text(text, color = c.secondaryText, fontSize = 13.sp, maxLines = 1)
    }
}

/**
 * A slider row: its name at the left, its value at the right, a thin track with a blue fill and
 * thumb under them. [width] [Dp.Unspecified]: as wide as the row it stands in (a group's rows reach
 * across a wider phone). [onLet]: the finger lifted, or its drag was taken back, after the last change.
 * With [onReset], a tap on the thumb itself changes nothing and a double-tap there is told to it.
 */
@Composable
fun SliderRow(name: String, value: Float, text: String = percentText(value), width: Dp = stretched(PocketSize.StudioRowWidth, LocalWidthExtra.current), onLet: () -> Unit = {}, onReset: (() -> Unit)? = null, onChange: (Float) -> Unit) {
    val c = LocalPocketColors.current
    val reset by rememberUpdatedState(onReset)
    val shows by rememberUpdatedState(value)
    val change by rememberUpdatedState(onChange)
    val let by rememberUpdatedState(onLet)
    Column(Modifier.then(if (width == Dp.Unspecified) Modifier.fillMaxWidth() else Modifier.width(width)).height(PocketSize.StudioRowHeight)) {
        Row(Modifier.fillMaxWidth()) {
            Text(name, Modifier.weight(1f), color = c.rowText, fontSize = 15.sp, maxLines = 1)
            Text(text, color = c.rowText, fontSize = 15.sp)
        }
        Spacer(Modifier.height(12.dp))
        BoxWithConstraints(
            Modifier.fillMaxWidth().height(24.dp).pointerInput(Unit) {
                detectKnobTaps(
                    onKnob = { p -> reset != null && kotlin.math.abs(p.x - 8.dp.toPx() - (size.width - 16.dp.toPx()) * shows.coerceIn(0f, 1f)) <= KnobReach.toPx() },
                    onTap = { p ->
                        change((p.x / size.width).coerceIn(0f, 1f))
                        let()
                    },
                    onDoubleTap = { reset?.invoke() },
                )
            }.pointerInput(Unit) {
                detectHorizontalDragGestures(onDragEnd = { let() }, onDragCancel = { let() }) { ch, _ -> change((ch.position.x / size.width).coerceIn(0f, 1f)) }
            },
            contentAlignment = Alignment.CenterStart,
        ) {
            val w = maxWidth
            Box(Modifier.fillMaxWidth().height(3.dp).clip(CircleShape).background(c.track))
            Box(Modifier.width(w * value.coerceIn(0f, 1f)).height(3.dp).clip(CircleShape).background(c.accent))
            Box(Modifier.offset(x = (w - 16.dp) * value.coerceIn(0f, 1f)).size(16.dp).clip(CircleShape).background(c.accent).border(1.dp, c.onAccent, CircleShape))
        }
    }
}

/**
 * Back while [open] shuts what is open inside a panel ([close]: a page, a chooser, a keypad, a
 * swiped row) and leaves the panel open; a menu or an alert over it ([vm]'s) goes first.
 */
@Composable
fun InnerBack(open: Boolean, vm: PocketViewModel? = null, close: () -> Unit) {
    androidx.activity.compose.BackHandler(innerBackTakes(open, vm?.menu != null, vm?.alert != null), close)
}

/** Whether Back goes to what is [open] inside a panel: not while a [menu] or an [alert] stands over it. */
fun innerBackTakes(open: Boolean, menu: Boolean, alert: Boolean): Boolean = open && !menu && !alert
