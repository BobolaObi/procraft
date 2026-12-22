package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.tr
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.ui.PcIcons

/**
 * The floating tool cards over the canvas (Crop & Resize, Drawing Guide), as measured on a
 * 390 × 844-pt phone: a small bar at the bottom first, pulled up into a card as tall as its page.
 */
object CardSize {
    // the bar: 36 in from the sides, 65 tall, 28 above the screen's bottom
    val BarInset = 36.dp
    val BarHeight = 65.dp
    val BarBottom = 28.dp
    val BarGrabberWidth = 66.dp
    val BarGrabberHeight = 23.dp
    val BarGrabberAbove = 5.dp
    val BarTitleX = 15.dp
    val BarButton = 31.dp
    val BarDoneEnd = 9.dp
    val BarButtonGap = 17.dp

    // the card: 8 in from the sides, its foot 8 above the screen's
    val Inset = 8.dp
    val Bottom = 8.dp
    val Corner = 32.dp
    val GrabberTop = 4.5.dp
    val GrabberWidth = 36.dp
    val GrabberHeight = 5.dp

    /** The header: 42-pt discs 15 under the card's top, Done 15.3 in from its right, Cancel 11.3 before it. */
    val HeadTop = 15.dp
    val HeadButton = 42.dp
    val HeadDoneEnd = 15.3.dp
    val HeadGap = 11.3.dp
    val TitleX = 27.dp

    /** The pages' heights. */
    val CropHeight = 450.6.dp
    val GuideHeight = 483.2.dp
    val SymmetryHeight = 425.7.dp

    /** What a card leaves above it on a short (turned) screen. */
    val TopRoom = 16.dp
}

/** The bar on a [width] × [height] screen. */
fun cardBarFrame(width: Dp, height: Dp): CardFrame =
    CardFrame(CardSize.BarInset, height - CardSize.BarBottom - CardSize.BarHeight, width - CardSize.BarInset * 2, CardSize.BarHeight)

/** The card [tall] points tall (less where the screen is too short) on a [width] × [height] screen. */
fun cardFrame(width: Dp, height: Dp, tall: Dp): CardFrame {
    val h = tall.coerceAtMost(height - CardSize.Bottom - CardSize.TopRoom).coerceAtLeast(CardSize.BarHeight)
    return CardFrame(CardSize.Inset, height - CardSize.Bottom - h, width - CardSize.Inset * 2, h)
}

/** The header's Cancel and Done discs' left edges on card [f]. */
fun cardHeadX(f: CardFrame): Pair<Dp, Dp> {
    val done = f.x + f.width - CardSize.HeadDoneEnd - CardSize.HeadButton
    return done - CardSize.HeadGap - CardSize.HeadButton to done
}

/** The cards' own colours: the light ones as measured, the dark ones the tablet's crop settings'. */
data class CardColors(
    val card: Color,
    /** Crop & Resize's groups, and the Drawing Guide's rows and kinds. */
    val group: Color,
    val guideGroup: Color,
    val field: Color,
    val ink: Color,
    val title: Color,
    val label: Color,
    val grabber: Color,
    /** The bar's Cancel disc, and the header's. */
    val cancel: Color,
    val headCancel: Color,
    val cross: Color,
    val done: Color,
    /** The lines between rows, a slider's track past its thumb, a value's pill, a picker's capsule, the kinds' glyphs. */
    val line: Color,
    val track: Color,
    val pill: Color,
    val capsule: Color,
    val glyph: Color,
    /** The crop's frame marks and quarter lines. */
    val mark: Color,
    val grid: Color,
    /** Animation and Page Assist's bar: its fill, title, round buttons and their glyphs, and the frames' strip. */
    val bar: Color,
    val barTitle: Color,
    val barButton: Color,
    val barGlyph: Color,
    val strip: Color,
)

val CardLight = CardColors(
    card = Color(0xFFECEFF0), group = Color(0xFFE0E2E3), guideGroup = Color(0xFFDEE0E1), field = Color(0xFFD3D5D6), ink = Color(0xFF000000),
    title = Color(0xFF484B49), label = Color(0xFF565756), grabber = Color(0xFFB3B4B8), cancel = Color(0xFFFFFFFF), headCancel = Color(0xFFEDEDED),
    cross = Color(0xFF151718), done = Color(0xFF0081F5), line = Color(0xFFC8CACB), track = Color(0xFFF0F0F0), pill = Color(0xFFE4E4E4),
    capsule = Color(0xFFCCCECF), glyph = Color(0xFF393939), mark = Color(0xFF474747), grid = Color(0x99606060),
    bar = Color(0xFFF2F2F2), barTitle = Color(0xFF393939), barButton = Color(0xFFFAFAFA), barGlyph = Color(0xFF000000), strip = Color(0xFFD5D7D8),
)

val CardDark = CardColors(
    card = Color(0xF21F1F1F), group = Color(0xFF2A2A2A), guideGroup = Color(0xFF2A2A2A), field = Color(0xFF242424), ink = Color(0xFFD2D2D2),
    title = Color(0xFFD2D2D2), label = Color(0xFF8E8E93), grabber = Color(0x7AC6C6C6), cancel = Color(0xFF4C4C4C), headCancel = Color(0xFF3A3A3A),
    cross = Color(0xFFD2D2D2), done = Color(0xFF0076FD), line = Color(0xFF3A3A3A), track = Color(0xFF3A3A3A), pill = Color(0xFF242424),
    capsule = Color(0xFF3A3A3A), glyph = Color(0xFFD2D2D2), mark = Color(0xFFD0D0D0), grid = Color(0x66C8C8C8),
    bar = Color(0xFF2A2A2A), barTitle = Color(0xFFC5C5C5), barButton = Color(0xFF3A3A3A), barGlyph = Color(0xFFC5C5C5), strip = Color(0xFF474747),
)

@Composable
fun cardColors(): CardColors = if (LocalPocketColors.current.light) CardLight else CardDark

/** A drag on a grabber: up pulls the card up ([onTall] true), down lets it back to the bar. */
fun Modifier.cardGrab(onTall: (Boolean) -> Unit): Modifier = pointerInput(Unit) {
    var dragged = 0f
    detectVerticalDragGestures(
        onDragStart = { dragged = 0f },
        onDragEnd = {
            if (dragged < -GRAB_PX * density) onTall(true)
            if (dragged > GRAB_PX * density) onTall(false)
        },
    ) { _, dy -> dragged += dy }
}

/** How far a grabber is dragged, in points, before the card moves. */
private const val GRAB_PX = 8f

@Composable
private fun Grab(k: CardColors, width: Dp, height: Dp, barWidth: Dp, barHeight: Dp, modifier: Modifier) {
    Box(modifier.size(width, height), contentAlignment = Alignment.Center) {
        Box(Modifier.size(barWidth, barHeight).clip(CircleShape).background(k.grabber))
    }
}

/** Cancel (a light disc with a cross) or Done (a blue one with a tick), [side] across. */
@Composable
fun CardButton(k: CardColors, done: Boolean, side: Dp, fill: Color, onClick: () -> Unit) {
    Box(Modifier.size(side).clip(CircleShape).background(if (done) k.done else fill).clickable(onClick = onClick), contentAlignment = Alignment.Center) {
        Icon(if (done) PcIcons.Tick else PcIcons.Cross, if (done) tr("Done") else tr("Cancel"), Modifier.size(side * 0.55f), tint = if (done) Color.White else k.cross)
    }
}

/** The bar: its [title], Cancel and Done, and its grabber; a tap or a drag up pulls it up. */
@Composable
fun CardBar(title: String, k: CardColors, f: CardFrame, onTall: (Boolean) -> Unit, onEnd: (Boolean) -> Unit) {
    Box(
        Modifier.offset(f.x, f.y).size(f.width, f.height).shadow(10.dp, CircleShape).clip(CircleShape).background(k.card).cardGrab(onTall)
            .pointerInput(Unit) { detectTapGestures { onTall(true) } },
    ) {
        Text(title, Modifier.align(Alignment.CenterStart).padding(start = CardSize.BarTitleX), color = k.title, fontSize = 18.sp, fontWeight = FontWeight.Bold, maxLines = 1)
        Row(Modifier.align(Alignment.CenterEnd).padding(end = CardSize.BarDoneEnd), verticalAlignment = Alignment.CenterVertically) {
            CardButton(k, false, CardSize.BarButton, k.cancel) { onEnd(false) }
            Box(Modifier.width(CardSize.BarButtonGap))
            CardButton(k, true, CardSize.BarButton, k.cancel) { onEnd(true) }
        }
    }
    Grab(
        k, CardSize.BarGrabberWidth, CardSize.BarGrabberHeight, CardSize.GrabberWidth, 4.dp,
        Modifier.offset(f.x + (f.width - CardSize.BarGrabberWidth) / 2, f.y - CardSize.BarGrabberAbove).cardGrab(onTall),
    )
}

/**
 * Tells as the last finger (or the pen, or the mouse's button) on it lifts, whatever took the touch
 * on it: a slider dragged has its last change by then.
 */
@Composable
internal fun Modifier.onLetGo(act: () -> Unit): Modifier {
    val now by rememberUpdatedState(act)
    return pointerInput(Unit) {
        awaitPointerEventScope {
            while (true) {
                val e = awaitPointerEvent(androidx.compose.ui.input.pointer.PointerEventPass.Final)
                if (e.type == androidx.compose.ui.input.pointer.PointerEventType.Release && e.changes.none { it.pressed }) now()
            }
        }
    }
}

/**
 * The card pulled up: its grabber, the [header] (the title with Cancel and Done, by [CardHeader])
 * and the page's [content], placed from the card's top.
 */
@Composable
fun ToolCard(k: CardColors, f: CardFrame, onTall: (Boolean) -> Unit, header: @Composable BoxScope.() -> Unit, onLetGo: () -> Unit = {}, content: @Composable BoxScope.() -> Unit) {
    val shape = SmoothCornerShape(CardSize.Corner)
    Box(Modifier.offset(f.x, f.y).size(f.width, f.height).shadow(12.dp, shape).clip(shape).background(k.card).pointerInput(Unit) { detectTapGestures { } }.onLetGo(onLetGo)) {
        Grab(k, f.width, CardSize.HeadTop, CardSize.GrabberWidth, CardSize.GrabberHeight, Modifier.cardGrab(onTall))
        // the title's row drags the card as its grabber does (its buttons still take taps)
        Box(Modifier.offset(y = CardSize.HeadTop).fillMaxWidth().height(CardSize.HeadButton).cardGrab(onTall), content = header)
        content()
    }
}

/** A card's header: its [title] at the left, Cancel and Done at the right. */
@Composable
fun BoxScope.CardHeader(title: String, k: CardColors, f: CardFrame, onEnd: (Boolean) -> Unit) {
    val (cancel, done) = cardHeadX(f)
    Text(title, Modifier.align(Alignment.CenterStart).padding(start = CardSize.TitleX), color = k.title, fontSize = 21.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1)
    Box(Modifier.offset(x = cancel - f.x)) { CardButton(k, false, CardSize.HeadButton, k.headCancel) { onEnd(false) } }
    Box(Modifier.offset(x = done - f.x)) { CardButton(k, true, CardSize.HeadButton, k.headCancel) { onEnd(true) } }
}
