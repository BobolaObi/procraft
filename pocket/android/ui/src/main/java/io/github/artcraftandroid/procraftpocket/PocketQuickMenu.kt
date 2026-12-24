package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.tr
import android.graphics.BlurMaskFilter
import android.os.Build
import android.view.MotionEvent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalTextStyle
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Paint
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.drawOutline
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.QuickAction
import io.github.artcraftandroid.procraft.core.quickActionLabel
import io.github.artcraftandroid.procraft.ui.PcIcons
import kotlin.math.hypot

/**
 * QuickMenu as measured (qm*, a 390 x 844 phone): seven capsules 100 x 52, fully round, 9 apart,
 * in a hexagon whose middle is the screen's middle wherever the double tap was: the menu's name in
 * the middle, its six buttons round it clockwise from the top. Dark, the middle is light glass
 * (#D5D5D5-#E2E2E2) with near-black words and the buttons translucent grey (#7A7B7A over white)
 * with #F6F6F6 words, 15 regular; light, the two swap, flat (buttons #E2E2E2, middle #7A7B7A).
 */
object QuickMenuSize {
    val Button = 100.dp
    val ButtonHeight = 52.dp
    val Gap = 9.dp
    val LabelSize = 15f
    /** The widest words a capsule holds at their own size (the phone's "Flip horizontally" reads 90 across). */
    val LabelWidth = 90.dp
    /** Longer words shrink to fit, down to [LabelLeast] of their size, as wide as [LabelMostWidth] (the phone's "Hue, Saturation, Brightness": 98, 1 in from each end, at 57%). */
    val LabelMostWidth = 98.dp
    const val LabelLeast = 0.57f
    val Middle = Color(0xFFDCDCDC)
    val MiddleInk = Color(0xFF0F0F0F)

    /** #6B6C6B at 90%: #7A7B7A over white, darker over grey paint. */
    val ButtonFill = Color(0xE66B6C6B)
    val ButtonInk = Color(0xFFF6F6F6)

    // light: the colours swap, flat
    val ButtonLight = Color(0xFFE2E2E2)
    val ButtonInkLight = Color(0xFF0F0F0F)
    val MiddleLight = Color(0xFF7A7B7A)
    val MiddleInkLight = Color(0xFFF6F6F6)

    /** A hold turns the button blue (a chosen row's) within this, and opens Set Action at [HoldMs], fading in over [CardFadeMs]. */
    const val HeldFadeMs = 400
    const val HoldMs = 500L
    const val CardFadeMs = 200

    // the list card: 240 x 300 on the menu's middle (x 75-315, y 272-572), an eased corner of 34.2;
    // its header 47 tall, "QuickMenu" bold 21 in, "+" an ink 21.3 square at 199.3, 18.3; the rows
    // full capsules 224 x 48, 8 in, the first 55 down, 50 apart; a list scrolls in y 53-292
    val ListWidth = 240.dp
    val ListHeight = 300.dp
    val ListCorner = 34.2.dp
    val ListHeader = 47.dp
    val ListTitleX = 21.dp
    val SubTitleX = 40.7.dp
    val ListPlusX = 194.dp
    val ListPlusTop = 13.dp
    val ListPlus = 32.dp
    val BackX = 6.7.dp
    val BackTop = 11.9.dp
    val Back = 34.dp
    val RowX = 8.dp
    val RowTop = 55.dp
    val RowHeight = 48.dp
    val RowPitch = 50.dp
    val RowLabelX = 17.dp
    val RowCorner = 24.dp
    val ListTop = 53.dp
    val ListInset = 2.dp
    val SetListHeight = 239.dp
    /** Set Action's blue row: its top this far under the list's top, opened by a hold, or back from a sub-list. */
    val HeldRowTop = 56.dp
    val BackRowTop = 98.dp
    /** A row's chevron: 22 across, its box's right end this far in from the row's (the ink 11.7 in). */
    val Chevron = 22.dp
    val ChevronEnd = 4.4.dp

    // a row swiped left: it slides 84 and a red Delete 63 x 42 stands 4.3 in from its right end
    val SwipeShift = 84.dp
    val DeleteWidth = 63.dp
    val DeleteHeight = 42.dp
    /** Delete's top under its row's (329 for a row at 327: 2 down, 4 up from its foot). */
    val DeleteTop = 2.dp
    val DeleteEnd = 4.3.dp
    val DeleteCorner = 16.dp
    val Delete = Color(0xFFFE4245)
    val DeleteLight = Color(0xFFFE383B)

    // dark
    val Header = Color(0xFF3B3B3B)
    val Title = Color(0xFFC6C6C6)
    val Plus = Color(0xFFBFBFBF)
    val Body = Color(0xFF2D2D2D)
    val Row = Color(0xFF343434)
    val RowInk = Color(0xFFC0C0C0)
    val Placeholder = Color(0xFF4498FB)

    // light: frosted glass, lighter at the top and foot than over the hidden middle
    val HeaderLight = Color(0xFFE6E6E6)
    val BodyLight = Color(0xFFE0E0E0)
    val TitleLight = Color(0xFF373737)
    val PlusLight = Color(0xFF5B5C5B)
    val RowLight = Color(0xFFECECEC)
    val RowInkLight = Color(0xFF000000)
    val PlaceholderLight = Color(0xFF1973C6)

    /** The light card's shadow: even all round, #E2 at its edge over white, near white 50 out. */
    const val ShadowAlpha = 0.23f
    val ShadowSigma = 22.dp
}

/** QuickMenu's colours on the [light] or dark interface: the buttons, the middle, the list card's. */
data class QuickColours(
    val button: Color, val buttonInk: Color, val middle: Color, val middleInk: Color,
    val header: Color, val body: Brush, val title: Color, val plus: Color, val row: Color, val rowInk: Color,
    val placeholder: Color, val typed: Color, val delete: Color,
)

fun quickColours(light: Boolean): QuickColours {
    val s = QuickMenuSize
    return if (light) {
        QuickColours(
            s.ButtonLight, s.ButtonInkLight, s.MiddleLight, s.MiddleInkLight, s.HeaderLight,
            Brush.verticalGradient(listOf(s.HeaderLight, s.BodyLight, s.HeaderLight)), s.TitleLight, s.PlusLight, s.RowLight, s.RowInkLight,
            s.PlaceholderLight, Color.Black, s.DeleteLight,
        )
    } else {
        QuickColours(
            s.ButtonFill, s.ButtonInk, s.Middle, s.MiddleInk, s.Header, SolidColor(s.Body), s.Title, s.Plus, s.Row, s.RowInk,
            s.Placeholder, Color.White, s.Delete,
        )
    }
}

/** Each of the six buttons' middle from the menu's middle, clockwise from the top (as the core keeps their order). */
fun quickMenuSlot(slot: Int): Pair<Dp, Dp> {
    val s = QuickMenuSize
    val across = s.Button + s.Gap
    val down = s.ButtonHeight + s.Gap
    return when (slot) {
        0 -> 0.dp to -down
        1 -> across to -down / 2
        2 -> across to down / 2
        3 -> 0.dp to down
        4 -> -across to down / 2
        else -> -across to -down / 2
    }
}

/** While a card (the list, Set Action) is up, the top and bottom buttons hide with the middle; the four at the sides stay, under it. */
fun quickSlotShows(slot: Int, card: Boolean): Boolean = !card || (slot != 0 && slot != 3)

/** A button's words: the core's for its action ("No Action" too: such a button looks like any other). */
fun quickButtonLabel(a: QuickAction): String = quickActionLabel(a)

/**
 * A finger's double tap on the canvas, told from the touches: two quick taps (each let go within
 * [tapMs] without moving or a second finger), the second down within [betweenMs] of the first's
 * lift and near where it went down.
 */
class DoubleTaps(private val tapMs: Long = 300L, private val betweenMs: Long = 300L) {
    private var downX = 0f
    private var downY = 0f
    private var downT = 0L
    private var finger = false
    private var moved = false
    private var joined = false
    private var lastX = 0f
    private var lastY = 0f
    private var lastUp = -1L

    fun down(x: Float, y: Float, t: Long, isFinger: Boolean) {
        downX = x
        downY = y
        downT = t
        finger = isFinger
        moved = false
        joined = false
    }

    fun join() {
        joined = true
    }

    fun move(x: Float, y: Float, slop: Float) {
        if (hypot(x - downX, y - downY) > slop) moved = true
    }

    /** Let go at [t]: whether this was the second tap of a double tap (the first within [near] of it). */
    fun up(t: Long, near: Float): Boolean {
        val tap = finger && !moved && !joined && t - downT <= tapMs
        if (!tap) {
            lastUp = -1L
            return false
        }
        if (lastUp >= 0L && downT - lastUp <= betweenMs && hypot(downX - lastX, downY - lastY) <= near) {
            lastUp = -1L
            return true
        }
        lastUp = t
        lastX = downX
        lastY = downY
        return false
    }

    fun cancel() {
        joined = true
        lastUp = -1L
    }

    /** Follows [e] ([isFinger]: its pointer a finger): true at the lift that ends a double tap. */
    fun track(e: MotionEvent, isFinger: Boolean, slop: Float, near: Float): Boolean {
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN -> down(e.x, e.y, e.eventTime, isFinger)
            MotionEvent.ACTION_POINTER_DOWN -> join()
            MotionEvent.ACTION_MOVE -> move(e.x, e.y, slop)
            MotionEvent.ACTION_UP -> return up(e.eventTime, near)
            MotionEvent.ACTION_CANCEL -> cancel()
        }
        return false
    }
}


/**
 * QuickMenu open over the canvas: its name in the middle (a tap opens the list of menus), its six
 * buttons round it (a tap runs one and closes it; a hold turns it blue and opens Set Action); a tap
 * elsewhere closes it, nothing done.
 */
@Composable
fun QuickMenuLayer(vm: PocketViewModel) {
    val s = QuickMenuSize
    val q = vm.quick
    val menu = q.menu ?: return
    val k = quickColours(LocalPocketColors.current.light)
    val accent = LocalPocketColors.current.accent
    BoxWithConstraints(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { q.close() } }) {
        // the cards stand still as the keyboard comes up over them (the tallest the screen has been)
        var tallest by remember { mutableStateOf(0.dp) }
        if (maxHeight > tallest) tallest = maxHeight
        val cx = maxWidth / 2
        val cy = tallest / 2
        val card = q.listOpen || q.setting != null
        for (i in 0 until 6) {
            if (!quickSlotShows(i, card)) continue
            androidx.compose.runtime.key(i) {
                val (dx, dy) = quickMenuSlot(i)
                val held = q.held == i
                val fill by animateColorAsState(if (held) accent else k.button, tween(if (held) s.HeldFadeMs else 0), label = "held")
                QuickCapsule(vm.quickSlotLabel(i), cx + dx, cy + dy, fill, if (held) Color.White else k.buttonInk, slot = i, vm = vm)
            }
        }
        if (!card) QuickCapsule(menu.name, cx, cy, k.middle, k.middleInk, slot = null, vm = vm)
        if (q.listOpen) QuickMenuList(vm, k, cx, cy)
        AnimatedVisibility(q.setting != null, enter = fadeIn(tween(s.CardFadeMs)), exit = ExitTransition.None) {
            QuickSetAction(vm, k, cx, cy)
        }
    }
}

/** One of QuickMenu's capsules, its middle at ([x], [y]): button [slot] (a tap runs it, a hold sets it), or the middle (null: a tap lists the menus). */
@Composable
private fun QuickCapsule(label: String, x: Dp, y: Dp, fill: Color, ink: Color, slot: Int?, vm: PocketViewModel) {
    val s = QuickMenuSize
    val q = vm.quick
    val touch = Modifier.pointerInput(slot) {
        awaitEachGesture {
            awaitFirstDown().consume()
            if (slot == null) {
                if (waitForUpOrCancellation()?.also { it.consume() } != null) q.openList()
                return@awaitEachGesture
            }
            q.press(slot)
            var ended = false
            val up = withTimeoutOrNull(s.HoldMs) { waitForUpOrCancellation().also { ended = true } }
            when {
                // held: Set Action, the button blue; letting go leaves it up
                !ended -> {
                    q.openSetAction(slot)
                    waitForUpOrCancellation()?.consume()
                }
                up != null -> {
                    up.consume()
                    q.letGo(slot)
                    vm.runQuickSlot(slot)
                }
                else -> q.letGo(slot)
            }
        }
    }
    Box(
        Modifier.offset(x - s.Button / 2, y - s.ButtonHeight / 2).size(s.Button, s.ButtonHeight).clip(CircleShape).background(fill).then(touch),
        contentAlignment = Alignment.Center,
    ) {
        // longer words are set smaller to fit, as the phone's are, never wrapped: measured in the
        // style they are drawn in, its letter spacing too
        val measurer = rememberTextMeasurer()
        val density = LocalDensity.current
        val base = LocalTextStyle.current
        val size = remember(label, base) { quickLabelSize { f -> with(density) { measurer.measure(label, quickLabelStyle(base, f)).size.width.toDp() } } }
        Text(label, color = ink, fontSize = size.sp, maxLines = 1, softWrap = false)
    }
}

/** The style a capsule's words are measured in at [size]: the [base] they are drawn in, its letter spacing kept. */
fun quickLabelStyle(base: TextStyle, size: Float): TextStyle = base.merge(TextStyle(fontSize = size.sp))

/**
 * A capsule's words' size: 15, or the largest that fits them in [QuickMenuSize.LabelWidth] by
 * [wideAt], their width at a size. Letter spacing keeps its width as the letters shrink, so the
 * size is found in a few steps, each aiming a hair inside by the width it last read. Words that
 * would go under [QuickMenuSize.LabelLeast] of 15 there may run as wide as
 * [QuickMenuSize.LabelMostWidth] instead, to stay nearer that size (never past it).
 */
fun quickLabelSize(wideAt: (Float) -> Dp): Float {
    val s = QuickMenuSize
    val size = fitSize(s.LabelWidth, s.LabelSize, wideAt)
    val least = s.LabelSize * s.LabelLeast
    if (size >= least) return size
    return maxOf(size, minOf(least, fitSize(s.LabelMostWidth, s.LabelSize, wideAt)))
}

private fun fitSize(width: Dp, from: Float, wideAt: (Float) -> Dp): Float {
    var size = from
    repeat(QUICK_FIT_STEPS) {
        val wide = wideAt(size)
        if (wide <= width) return size
        size *= (width - QUICK_FIT_SLACK) / wide
    }
    return size
}

private const val QUICK_FIT_STEPS = 6
private val QUICK_FIT_SLACK = 0.25.dp

/** A capsule's words' size: 15, or smaller to fit [QuickMenuSize.LabelWidth] when they'd be [width] across at 15 (under 57%, up to [QuickMenuSize.LabelMostWidth]). */
fun quickLabelSize(width: Dp): Float {
    val s = QuickMenuSize
    if (width <= s.LabelWidth) return s.LabelSize
    val size = s.LabelSize * (s.LabelWidth / width)
    val least = s.LabelSize * s.LabelLeast
    return if (size >= least) size else maxOf(size, minOf(least, s.LabelSize * (s.LabelMostWidth / width)))
}

/** The list card's and Set Action's box: 240 x 300 on the menu's middle, the eased corner, frosted, its shadow even all round. */
@Composable
private fun QuickCard(k: QuickColours, cx: Dp, cy: Dp, content: @Composable () -> Unit) {
    val s = QuickMenuSize
    val shape = SmoothCornerShape(s.ListCorner)
    val shadow = if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) {
        Modifier.shadow(14.dp, shape)
    } else {
        Modifier.drawWithCache {
            val outline = shape.createOutline(Size(size.width, size.height), layoutDirection, this)
            val paint = Paint().apply { color = Color.Black.copy(alpha = s.ShadowAlpha) }
            paint.asFrameworkPaint().maskFilter = BlurMaskFilter(blurRadiusFor(s.ShadowSigma.toPx()), BlurMaskFilter.Blur.NORMAL)
            onDrawBehind { drawIntoCanvas { it.drawOutline(outline, paint) } }
        }
    }
    Box(
        Modifier.offset(cx - s.ListWidth / 2, cy - s.ListHeight / 2).size(s.ListWidth, s.ListHeight).then(shadow).clip(shape)
            .background(k.body).pointerInput(Unit) { detectTapGestures { } },
    ) {
        Box(Modifier.fillMaxWidth().height(s.ListHeader).background(k.header))
        content()
    }
}

/** A card's title: bold 17 at [x], in the header's middle. */
@Composable
private fun QuickTitle(title: String, x: Dp, k: QuickColours) {
    val s = QuickMenuSize
    Box(Modifier.fillMaxWidth().height(s.ListHeader), contentAlignment = Alignment.CenterStart) {
        Text(title, Modifier.padding(start = x), color = k.title, fontSize = 17.sp, fontWeight = FontWeight.Bold, maxLines = 1, softWrap = false)
    }
}

/** One of a card's rows: a full capsule 224 x 48 at [top] in its list, blue with bold white words when [chosen], a chevron when it opens a sub-list. */
@Composable
private fun QuickRow(
    label: String, top: Dp, chosen: Boolean, k: QuickColours, chevron: Boolean = false, shift: Dp = 0.dp,
    modifier: Modifier = Modifier, words: @Composable (() -> Unit)? = null,
) {
    val s = QuickMenuSize
    val c = LocalPocketColors.current
    val ink = if (chosen) Color.White else k.rowInk
    Box(
        Modifier.offset(s.RowX + shift, top).size(s.ListWidth - s.RowX * 2, s.RowHeight).clip(RoundedCornerShape(s.RowCorner))
            .background(if (chosen) c.accent else k.row).then(modifier),
        contentAlignment = Alignment.CenterStart,
    ) {
        if (words != null) {
            words()
        } else {
            Text(
                label, Modifier.padding(start = s.RowLabelX, end = if (chevron) s.Chevron + s.ChevronEnd else s.RowLabelX), color = ink,
                fontSize = 17.sp, fontWeight = if (chosen) FontWeight.Bold else FontWeight.Normal, maxLines = 1, softWrap = false,
            )
        }
        if (chevron) Icon(PcIcons.ChevronRight, null, Modifier.align(Alignment.CenterEnd).padding(end = s.ChevronEnd).size(s.Chevron), tint = ink)
    }
}

/**
 * QuickMenu's list of menus over it: "QuickMenu" with "+" (a new menu at the top), a row each; a
 * tap on the menu in use types its name in place, on another makes that the one in use; a row
 * swiped left shows a red Delete. A tap beside the card closes it, QuickMenu staying open.
 */
@Composable
private fun QuickMenuList(vm: PocketViewModel, k: QuickColours, cx: Dp, cy: Dp) {
    val s = QuickMenuSize
    val q = vm.quick
    val focus = LocalFocusManager.current
    Box(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { focus.clearFocus(); q.closeList() } })
    QuickCard(k, cx, cy) {
        QuickTitle("QuickMenu", s.ListTitleX, k)
        Box(Modifier.offset(s.ListPlusX, s.ListPlusTop).size(s.ListPlus).clip(CircleShape).pointerInput(Unit) { detectTapGestures { q.add() } }) {
            Icon(PcIcons.Add, tr("Add"), Modifier.size(s.ListPlus), tint = k.plus)
        }
        // the card's empty body closes a swiped row
        Box(
            Modifier.offset(0.dp, s.ListTop).size(s.ListWidth, s.SetListHeight).pointerInput(Unit) { detectTapGestures { q.swiped = null } }
                .verticalScroll(rememberScrollState()),
        ) {
            Box(Modifier.size(s.ListWidth, quickListHeight(q.menus.size).dp)) {
                q.menus.forEachIndexed { i, m -> QuickMenuRow(vm, k, i, m.name) }
            }
        }
    }
}

/** The list's row [i] (menu [name]): blue while in use, typed in place, swiped to its Delete. */
@Composable
private fun QuickMenuRow(vm: PocketViewModel, k: QuickColours, i: Int, name: String) {
    val s = QuickMenuSize
    val q = vm.quick
    val top = s.ListInset + s.RowPitch * i
    val swiped = q.swiped == i
    val shift by animateDpAsState(if (swiped) -s.SwipeShift else 0.dp, label = "swipe")
    if (swiped || shift < 0.dp) {
        Box(
            Modifier.offset(s.ListWidth - s.RowX - s.DeleteEnd - s.DeleteWidth, top + s.DeleteTop)
                .size(s.DeleteWidth, s.DeleteHeight).clip(RoundedCornerShape(s.DeleteCorner)).background(k.delete)
                .pointerInput(i) { detectTapGestures { q.delete(i) } },
            contentAlignment = Alignment.Center,
        ) { Text(tr("Delete"), color = Color.White, fontSize = 17.sp, maxLines = 1, softWrap = false) }
    }
    val chosen = q.marked && q.active == i && !swiped
    val renaming = q.renaming == i
    val gestures = Modifier
        .pointerInput(i) { detectTapGestures { q.tapRow(i) } }
        .pointerInput(i) {
            var dx = 0f
            detectHorizontalDragGestures(
                onDragStart = { dx = 0f },
                onDragEnd = { if (dx < -SWIPE_PX * density) q.swiped = i else if (dx > SWIPE_PX * density && q.swiped == i) q.swiped = null },
            ) { change, amount ->
                change.consume()
                dx += amount
            }
        }
    QuickRow(name, top, chosen || renaming, k, shift = shift, modifier = gestures, words = if (!renaming) null else ({ QuickRename(vm, k, i, name) }))
}

/** A swipe this far (dp) left opens a row's Delete; right, closes it. */
private const val SWIPE_PX = 24f

/** The menu's name typed in place: the field empty, the old name a dim placeholder; Return keeps what was typed (left empty, the old name). */
@Composable
private fun QuickRename(vm: PocketViewModel, k: QuickColours, i: Int, old: String) {
    val s = QuickMenuSize
    val q = vm.quick
    val focus = LocalFocusManager.current
    val asked = remember { FocusRequester() }
    var typed by remember(i) { mutableStateOf("") }
    LaunchedEffect(i) { runCatching { asked.requestFocus() } }
    Box(Modifier.padding(start = s.RowLabelX, end = s.RowLabelX).fillMaxWidth(), contentAlignment = Alignment.CenterStart) {
        if (typed.isEmpty()) Text(old, color = k.placeholder, fontSize = 17.sp, maxLines = 1, softWrap = false)
        BasicTextField(
            typed, { typed = it.take(40) }, Modifier.fillMaxWidth().focusRequester(asked),
            textStyle = TextStyle(color = k.typed, fontSize = 17.sp), singleLine = true,
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = {
                q.rename(i, typed)
                focus.clearFocus()
            }),
            cursorBrush = SolidColor(k.typed),
        )
    }
}

/**
 * Set Action for the button held: one flat list of the actions by name, the button's own blue;
 * Adjustments and Select brush open their sub-lists (a back chevron in the header). A pick sets
 * the button (not run) and closes the card, QuickMenu staying up; a tap beside it changes nothing.
 */
@Composable
private fun QuickSetAction(vm: PocketViewModel, k: QuickColours, cx: Dp, cy: Dp) {
    val s = QuickMenuSize
    val q = vm.quick
    val slot = q.setting ?: return
    val menu = q.menu ?: return
    val current = menu.slots.getOrNull(slot) ?: QuickAction.NONE
    val key = menu.brushes.getOrElse(slot) { 0uL }
    val page = q.page
    Box(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { q.closeSetAction() } })
    QuickCard(k, cx, cy) {
        if (page == QuickPage.Actions) {
            QuickTitle(quickPageTitle(page), s.ListTitleX, k)
        } else {
            QuickTitle(quickPageTitle(page), s.SubTitleX, k)
            Box(Modifier.offset(s.BackX, s.BackTop).size(s.Back).pointerInput(Unit) { detectTapGestures { q.pageUp() } }) {
                Icon(PcIcons.ChevronLeft, tr("Back"), Modifier.size(s.Back), tint = k.plus)
            }
        }
        val rows: List<QuickSetRow> = when (page) {
            QuickPage.Actions -> quickSetRows(q, io.github.artcraftandroid.procraft.core.phoneQuickActionsListed(), current) { quickActionLabel(it) }
            QuickPage.Adjustments -> {
                val listed = io.github.artcraftandroid.procraft.core.quickAdjustmentsListed()
                val blue = listed.indexOf(current).coerceAtLeast(0)
                listed.mapIndexed { i, a -> QuickSetRow(quickActionLabel(a), i == blue, false) { q.pick(a) } }
            }
            QuickPage.Sets -> {
                val sets = remember(vm.revision) { vm.session?.brushLibrary().orEmpty() }
                val mine = remember(key) { if (key == 0uL) null else vm.session?.quickBrush(key) }
                val blue = mine?.set?.toInt() ?: 0
                sets.mapIndexed { i, set -> QuickSetRow(set.name, i == blue, true) { q.openPage(QuickPage.Brushes(i)) } }
            }
            is QuickPage.Brushes -> {
                val set = remember(vm.revision, page.set) { vm.session?.brushLibrary()?.getOrNull(page.set) }
                val mine = remember(key) { if (key == 0uL) null else vm.session?.quickBrush(key) }
                val blue = if (mine != null && mine.set.toInt() == page.set) mine.index.toInt() else 0
                set?.brushes.orEmpty().mapIndexed { i, b -> QuickSetRow(b.name, i == blue, false) { vm.pickQuickBrush(b.id) } }
            }
        }
        val scroll = rememberScrollState()
        val density = LocalDensity.current
        LaunchedEffect(page) {
            val at = quickListScroll(rows.indexOfFirst { it.chosen }, rows.size, q.cameBack)
            scroll.scrollTo(with(density) { at.dp.roundToPx() })
        }
        Box(Modifier.offset(0.dp, s.ListTop).size(s.ListWidth, s.SetListHeight).verticalScroll(scroll)) {
            Box(Modifier.size(s.ListWidth, quickListHeight(rows.size).dp)) {
                rows.forEachIndexed { i, r ->
                    QuickRow(r.label, s.ListInset + s.RowPitch * i, r.chosen, k, chevron = r.opens, modifier = Modifier.pointerInput(page, i) { detectTapGestures { r.tap() } })
                }
            }
        }
    }
}

/** One of Set Action's rows: its words, blue when it is the button's, a chevron when it opens a sub-list; what a tap does. */
class QuickSetRow(val label: String, val chosen: Boolean, val opens: Boolean, val tap: () -> Unit)

/** Set Action's flat list from [listed] (null: Adjustments), [current] blue; Adjustments and Select brush open their sub-lists. */
fun quickSetRows(q: PocketQuick, listed: List<QuickAction?>, current: QuickAction, label: (QuickAction) -> String): List<QuickSetRow> = listed.map { a ->
    when (a) {
        null -> QuickSetRow(tr("Adjustments"), false, true) { q.openPage(QuickPage.Adjustments) }
        QuickAction.BRUSHES -> QuickSetRow(label(a), a == current, true) { q.openPage(QuickPage.Sets) }
        else -> QuickSetRow(label(a), a == current, false) { q.pick(a) }
    }
}
