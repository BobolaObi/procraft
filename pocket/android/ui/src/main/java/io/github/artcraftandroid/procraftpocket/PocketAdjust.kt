package io.github.artcraftandroid.procraftpocket

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.paddingFromBaseline
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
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
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.AdjustShown
import io.github.artcraftandroid.procraft.core.Adjustment
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.ChromaticKind
import io.github.artcraftandroid.procraft.core.GlitchKind
import io.github.artcraftandroid.procraft.core.GradientInfo
import io.github.artcraftandroid.procraft.core.HalftoneKind
import io.github.artcraftandroid.procraft.core.LiquifyKind
import io.github.artcraftandroid.procraft.core.NoiseKind
import io.github.artcraftandroid.procraft.core.PerspectiveKind
import io.github.artcraftandroid.procraft.ui.PcIcons
import kotlin.math.hypot
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * The adjustments over the canvas, as measured on a 390 × 844-pt phone. Most open as the tool
 * cards' bar (its name, a word on sliding the canvas, and Done) and pull up into a card of their
 * controls; the colour ones, Perspective Blur and Halftone open as their card at once; Gradient Map
 * opens its gradient library. A slide on the canvas changes the amount (the shared touches do it).
 */
object AdjustSize {
    // the bar (the tool cards' bar): its title 17 bold 15 in, baselines 34 (37.3 alone) and 49.3
    // under its top; Done a 37.6 grey disc centred 24.5 in from its right
    val BarTitleBaseline = 34.dp
    val BarTitleBaselineAlone = 37.3.dp
    val BarSubtitleBaseline = 49.3.dp
    val BarDone = 37.6.dp
    val BarDoneCentreEnd = 24.5.dp

    // the card: its title 20 bold 26 in, baselines 39.8 (43.5 alone) and 57.8 under its top; Done
    // the tool cards' 42 header disc, grey with a black tick
    val TitleX = 26.dp
    val TitleBaseline = 39.8.dp
    val TitleBaselineAlone = 43.5.dp
    val SubtitleBaseline = 57.8.dp

    // the kinds: 15 in, 38.4 tall, each an equal part, the chosen capsule 2.3 in from its sides and
    // 2 from the track's (81.4 wide of four); the rows' card 50 under them
    val KindsInset = 15.dp
    val KindsHeight = 38.4.dp
    val KindsPad = 2.dp
    val KindsPadX = 2.3.dp
    val KindsToRows = 50.dp

    // a slider row's name and value on one baseline 29 under the row's top
    val LabelBaseline = 29.dp

    // Noise's switch row and its Single / Multi list (4 under the rows' card)
    val SwitchRow = 42.2.dp
    val ListRow = 42.15.dp
    val ListGap = 4.dp

    // Curves: the graph 15 in, 76.2 under the top, 172.3 tall, corners 16; points 8 across
    val GraphTop = 76.2.dp
    val GraphHeight = 172.3.dp
    val GraphCorner = 16.dp
    val Point = 8.dp

    // Liquify: its way (224 wide) and Reset (118) 42 tall, 82.5 under the top, 15 and 241 in
    val LiquifyButtonsTop = 82.5.dp
    val LiquifyButtonHeight = 42.dp
    val LiquifyWayWidth = 224.dp
    val LiquifyResetX = 241.dp
    val LiquifyResetWidth = 118.dp
    val LiquifyGlyphX = 27.dp
    val LiquifyChevronEnd = 30.dp

    // Liquify Mode: a card 458.5 tall, rows 42.15 apart from 73.5 under its top
    val ModesHeight = 458.5.dp
    val ModesTop = 73.5.dp
    val ModeRow = 42.15.dp
    val ModeGlyphX = 15.dp
    val ModeGlyph = 43.dp
    val ModeLabelX = 72.dp

    // Gradient Map's library: 358 × 165, 16 in, 22 above the screen's foot
    val LibraryInset = 16.dp
    val LibraryWidth = 358.dp
    val LibraryHeight = 165.dp
    val LibraryBottom = 22.dp
    val LibraryTitleX = 27.dp
    val LibraryTitleBaseline = 32.7.dp
    val LibrarySubtitleBaseline = 53.dp
    val LibraryButton = 40.dp
    val LibraryButtonTop = 14.dp
    val LibraryAddX = 258.dp
    val LibraryDoneX = 306.dp

    // its strip of gradients: 12 in, 69 under the top, 334 × 81; the chosen card 126 × 72.3 (3 under
    // the strip's top), the others 109 × 63, all ending 75.5 under it, 5 apart; names 15 at 11 in,
    // the gradient a 14.3 band at the card's foot
    val StripX = 12.dp
    val StripTop = 69.dp
    val StripWidth = 334.dp
    val StripHeight = 81.dp
    val Chosen = Size(126f, 72.3f)
    val Other = Size(109f, 63f)
    val GradientFoot = 75.5.dp
    val GradientGap = 5.dp
    val GradientNameX = 11.dp
    val GradientBand = 14.3.dp

    // the pucks on the canvas: 45 across, a dot 6 in the middle
    val Puck = 45.dp
    val PuckDot = 6.dp
}

/** Curves' histogram is read from the layer at most this many pixels a side. */
const val HISTOGRAM_SIDE = 256u

/** How tall (of the graph) a value held by an even share of the layer (1/256 of its pixels) stands. */
const val HISTOGRAM_EVEN = 1f / 16f

/** Curves' histogram: each channel's colour, drawn in this order along the graph's foot. */
val HISTOGRAM_COLOURS = listOf(Color(0xFFFF0000), Color(0xFF00FF00), Color(0xFF0000FF))

/** A layer's histogram: red's, green's and blue's counts of the 256 values (768), over [pixels] pixels. */
class Histogram(val counts: IntArray, val pixels: Int)

/** Each channel's counts of its 256 values over [rgba]'s pixels as they show (premultiplied); a clear pixel counts in none, but in [Histogram.pixels]. */
fun channelHistogram(rgba: ByteArray): Histogram {
    val counts = IntArray(768)
    var i = 0
    while (i + 3 < rgba.size) {
        if (rgba[i + 3].toInt() and 0xFF != 0) {
            counts[rgba[i].toInt() and 0xFF]++
            counts[256 + (rgba[i + 1].toInt() and 0xFF)]++
            counts[512 + (rgba[i + 2].toInt() and 0xFF)]++
        }
        i += 4
    }
    return Histogram(counts, rgba.size / 4)
}

/**
 * How tall (0..1 of the graph) each value of [channel] (0 red, 1 green, 2 blue) stands: a value
 * held by an even share of the layer at [HISTOGRAM_EVEN], no taller than the graph. The ends (0
 * and 255: the empty and the full) are left out, standing at none.
 */
fun histogramHeights(h: Histogram, channel: Int): FloatArray {
    val out = FloatArray(256)
    if (h.pixels <= 0) return out
    for (v in 1..254) out[v] = (h.counts[channel * 256 + v] * 256f / h.pixels * HISTOGRAM_EVEN).coerceIn(0f, 1f)
    return out
}

/** Where the canvas's middle is in the window, through the view [matrix] (a, b, c, d, e, f) of a [width] × [height] canvas. */
fun canvasMiddle(matrix: List<Float>, width: Int, height: Int): Offset? {
    if (matrix.size < 6) return null
    val (x, y) = width / 2f to height / 2f
    return Offset(matrix[0] * x + matrix[2] * y + matrix[4], matrix[1] * x + matrix[3] * y + matrix[5])
}

/**
 * An adjustment's card: [height] (its foot 8 above the screen's), whether it says to slide the
 * canvas, and where its kinds and its rows begin under its top.
 */
data class AdjustCardShape(val height: Dp, val subtitle: Boolean, val kindsTop: Dp? = null, val rowsTop: Dp? = null)

/** The card of [a] as measured, or null for those with the bar alone. */
fun adjustCard(a: Adjustment): AdjustCardShape? = when (a) {
    Adjustment.HSB -> AdjustCardShape(308.5.dp, false, rowsTop = 70.8.dp)
    Adjustment.COLOR_BALANCE -> AdjustCardShape(358.5.dp, false, 66.8.dp, 116.8.dp)
    Adjustment.CURVES -> AdjustCardShape(350.5.dp, false, kindsTop = 266.2.dp)
    Adjustment.GLITCH -> AdjustCardShape(433.5.dp, true, 82.5.dp, 132.dp)
    Adjustment.LIQUIFY -> AdjustCardShape(498.5.dp, false, rowsTop = 136.2.dp)
    Adjustment.BLOOM -> AdjustCardShape(314.5.dp, true, rowsTop = 82.5.dp)
    Adjustment.CHROMATIC_ABERRATION -> AdjustCardShape(304.5.dp, true, 85.8.dp, 135.8.dp)
    Adjustment.NOISE -> AdjustCardShape(502.5.dp, true, 86.2.dp, 136.2.dp)
    Adjustment.PERSPECTIVE_BLUR -> AdjustCardShape(155.5.dp, true, kindsTop = 67.2.dp)
    Adjustment.HALFTONE -> AdjustCardShape(164.5.dp, true, kindsTop = 82.2.dp)
    else -> null
}

/** Those that open as the bar: the blurs, Sharpen and Clone have nothing more; the others pull up. */
fun adjustStartsAsBar(a: Adjustment): Boolean = a in setOf(
    Adjustment.GAUSSIAN_BLUR, Adjustment.MOTION_BLUR, Adjustment.SHARPEN, Adjustment.CLONE,
    Adjustment.GLITCH, Adjustment.LIQUIFY, Adjustment.BLOOM, Adjustment.CHROMATIC_ABERRATION, Adjustment.NOISE,
)

/** The bar's grabber shows on those that pull up into a card, and the card's on those that started as the bar. */
fun adjustPullsUp(a: Adjustment): Boolean = adjustStartsAsBar(a) && adjustCard(a) != null

/** What the bar and card say under the name. */
fun adjustSubtitle(a: Adjustment): String? = when (a) {
    Adjustment.LIQUIFY -> null
    Adjustment.CLONE -> CLONE_HINT
    else -> ADJUST_HINT
}

/** What the bar says under an adjustment's name: the canvas changes it. */
const val ADJUST_HINT = "Slide on the canvas to adjust"

/** What Clone's bar says: where it copies from stays put once its puck is held. */
const val CLONE_HINT = "Hold the puck to keep where it copies from"

/** The card's kinds, in order. */
fun adjustKinds(a: Adjustment, curveChannels: Int = 4): List<String> = when (a) {
    Adjustment.COLOR_BALANCE -> listOf("Shadows", "Midtones", "Highlights")
    Adjustment.CURVES -> listOf("Gamma", "Red", "Green", "Blue", "Alpha").take(curveChannels.coerceIn(1, 5))
    Adjustment.GLITCH -> listOf("Artifact", "Wave", "Signal", "Diverge")
    Adjustment.CHROMATIC_ABERRATION -> listOf("Perspective", "Displace")
    Adjustment.NOISE -> listOf("Clouds", "Billows", "Ridges")
    Adjustment.PERSPECTIVE_BLUR -> listOf("Positional", "Directional")
    Adjustment.HALFTONE -> listOf("Full Color", "Screen Print", "Newspaper")
    else -> emptyList()
}

val GLITCH_KINDS = listOf(GlitchKind.ARTIFACT, GlitchKind.WAVE, GlitchKind.SIGNAL, GlitchKind.DIVERGE)
val NOISE_KINDS = listOf(NoiseKind.CLOUDS, NoiseKind.BILLOWS, NoiseKind.RIDGES)
val CHROMA_KINDS = listOf(ChromaticKind.PERSPECTIVE, ChromaticKind.DISPLACE)
val PERSPECTIVE_KINDS = listOf(PerspectiveKind.POSITIONAL, PerspectiveKind.DIRECTIONAL)
val HALFTONE_KINDS = listOf(HalftoneKind.FULL_COLOR, HalftoneKind.SCREEN_PRINT, HalftoneKind.NEWSPAPER)

/** A glitch kind's sliders (Diverge's shifts run both ways). */
fun glitchRows(kind: GlitchKind): List<String> = when (kind) {
    GlitchKind.ARTIFACT, GlitchKind.SIGNAL -> listOf("Amount", "Block Size", "Zoom")
    GlitchKind.WAVE -> listOf("Amplitude", "Frequency", "Zoom")
    GlitchKind.DIVERGE -> listOf("Red shift", "Green shift", "Blue shift", "Zoom")
}

/** Colour balance's rows: the colour at each end. */
val BALANCE_ROWS = listOf("Yellow" to "Blue", "Magenta" to "Green", "Cyan" to "Red")

/** The ways Liquify works, in its Mode page's order. */
val LIQUIFY_WAYS = listOf(
    LiquifyKind.PUSH to "Push", LiquifyKind.TWIRL_RIGHT to "Twirl Right", LiquifyKind.TWIRL_LEFT to "Twirl Left",
    LiquifyKind.PINCH to "Pinch", LiquifyKind.EXPAND to "Expand", LiquifyKind.CRYSTALS to "Crystals",
    LiquifyKind.EDGE to "Edge", LiquifyKind.RECONSTRUCT to "Reconstruct",
)

/** A both-ways value (−1..1) as the card shows it: "None" at nothing, else a signed percentage. */
fun signedPercentText(v: Float): String {
    val p = (v.coerceIn(-1f, 1f) * 100f).roundToInt()
    return if (p == 0) "None" else "$p%"
}

/** The adjustments' own colours: the light ones as measured, the dark ones the cards' own. */
data class AdjustColors(val kindsTrack: Color, val kindsText: Color, val barDone: Color, val cardDone: Color, val tick: Color, val button: Color, val graph: Color, val graphLine: Color, val curve: Color, val point: Color, val balanceThumb: Color, val library: Color, val libraryButton: Color, val strip: Color, val gradientCard: Color, val gradientName: Color)

val AdjustLight = AdjustColors(
    kindsTrack = Color(0xFFE8E8EA), kindsText = Color(0xFF393939), barDone = Color(0xFFE7E9EA), cardDone = Color(0xFFEFEFEF), tick = Color(0xFF151718),
    button = Color(0xFFE4E4E4), graph = Color(0xFFE2E2E2), graphLine = Color(0xFFF8F8F8), curve = Color(0xFF000000), point = Color(0xFF116FE0),
    balanceThumb = Color(0xFF888989), library = Color(0xFFF3F3F3), libraryButton = Color(0xFFFAFAFA), strip = Color(0xFFD6D8D9),
    gradientCard = Color(0xFFF6F6F6), gradientName = Color(0xFF565756),
)

val AdjustDark = AdjustColors(
    kindsTrack = Color(0xFF2A2A2A), kindsText = Color(0xFFD2D2D2), barDone = Color(0xFF3A3A3A), cardDone = Color(0xFF3A3A3A), tick = Color(0xFFD2D2D2),
    button = Color(0xFF2A2A2A), graph = Color(0xFF2A2A2A), graphLine = Color(0xFF3A3A3A), curve = Color(0xFFFFFFFF), point = Color(0xFF0076FD),
    balanceThumb = Color(0xFF8E8E93), library = Color(0xF21F1F1F), libraryButton = Color(0xFF3A3A3A), strip = Color(0xFF2A2A2A),
    gradientCard = Color(0xFF3A3A3A), gradientName = Color(0xFFC1C1C1),
)

@Composable
fun adjustColors(): AdjustColors = if (LocalPocketColors.current.light) AdjustLight else AdjustDark

/** The open adjustment [kind] ([name] its list's name): its bar, card or library, and its pucks on the canvas. */
@Composable
fun AdjustmentPanel(vm: PocketViewModel, session: CanvasSession, kind: Adjustment, name: String, done: () -> Unit) {
    var shown by remember { mutableStateOf(session.adjustmentShown()) }
    val read = { shown = session.adjustmentShown() }
    // the canvas's slides and undo change it too, and its pucks move with the view
    LaunchedEffect(vm.revision, vm.viewTick) { shown = session.adjustmentShown() }
    var tall by remember(kind) { mutableStateOf(!adjustStartsAsBar(kind)) }
    var modes by remember(kind) { mutableStateOf(false) }
    val k = cardColors()
    val a = adjustColors()
    val title = if (kind == Adjustment.HSB) "HSB" else name
    // the bar pulls up into the card, and the card's grabber lets it back down
    val pull: ((Boolean) -> Unit)? = { up: Boolean -> tall = up }.takeIf { adjustPullsUp(kind) }
    // Chromatic Aberration's Perspective spreads from the canvas's middle: its puck sits there
    val chroma = if (kind == Adjustment.CHROMATIC_ABERRATION && shown.chromaKind == ChromaticKind.PERSPECTIVE) {
        remember(vm.viewTick, vm.revision) { session.info().let { canvasMiddle(session.viewMatrix(), it.width.toInt(), it.height.toInt()) } }
    } else {
        null
    }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        Pucks(shown, chroma)
        val card = adjustCard(kind)
        // read here: the card's own box hides the screen's size from what it holds
        val screenHeight = maxHeight
        when {
            kind == Adjustment.GRADIENT_MAP -> GradientLibrary(vm, session, shown, a, maxHeight - footButtons(), read, done)
            tall && modes && kind == Adjustment.LIQUIFY -> {
                val f = cardFrame(maxWidth, maxHeight - footButtons(), AdjustSize.ModesHeight)
                AdjustCardBox(f, k, { if (!it) modes = false }) { LiquifyModes(session, shown, k, f, read) { modes = false } }
            }
            tall && card != null -> {
                val f = cardFrame(maxWidth, maxHeight - footButtons(), card.height)
                AdjustCardBox(f, k, pull) {
                    AdjustHeader(title, if (card.subtitle) adjustSubtitle(kind) else null, k, a, f, done)
                    AdjustControls(vm, session, kind, card, shown, k, a, f, screenHeight, read) { modes = true }
                }
            }
            else -> AdjustBar(title, adjustSubtitle(kind), k, a, cardBarFrame(maxWidth, maxHeight - footButtons()), pull, done)
        }
    }
}

/** The bar: the name (and what to do) at the left, Done at the right; a grabber when it pulls up. */
@Composable
private fun AdjustBar(title: String, subtitle: String?, k: CardColors, a: AdjustColors, f: CardFrame, onTall: ((Boolean) -> Unit)?, done: () -> Unit) {
    Box(
        Modifier.offset(f.x, f.y).size(f.width, f.height).shadow(10.dp, CircleShape).clip(CircleShape).background(k.card)
            .then(if (onTall != null) Modifier.cardGrab(onTall).pointerInput(Unit) { detectTapGestures { onTall(true) } } else Modifier.pointerInput(Unit) { detectTapGestures { } }),
    ) {
        Text(
            title, Modifier.padding(start = CardSize.BarTitleX).paddingFromBaseline(top = if (subtitle != null) AdjustSize.BarTitleBaseline else AdjustSize.BarTitleBaselineAlone),
            color = k.title, fontSize = 17.sp, fontWeight = FontWeight.Bold, maxLines = 1,
        )
        if (subtitle != null) {
            Text(subtitle, Modifier.padding(start = CardSize.BarTitleX).paddingFromBaseline(top = AdjustSize.BarSubtitleBaseline), color = LocalPocketColors.current.accent, fontSize = 13.sp, maxLines = 1)
        }
        Box(Modifier.offset(f.width - AdjustSize.BarDoneCentreEnd - AdjustSize.BarDone / 2, (f.height - AdjustSize.BarDone) / 2)) {
            DoneDisc(AdjustSize.BarDone, a.barDone, a.tick, done)
        }
    }
    if (onTall != null) {
        Box(
            Modifier.offset(f.x + (f.width - CardSize.BarGrabberWidth) / 2, f.y - CardSize.BarGrabberAbove).size(CardSize.BarGrabberWidth, CardSize.BarGrabberHeight).cardGrab(onTall),
            contentAlignment = Alignment.Center,
        ) {
            Box(Modifier.size(CardSize.GrabberWidth, 4.dp).clip(CircleShape).background(k.grabber))
        }
    }
}

/** Done: a grey disc with a tick. */
@Composable
private fun DoneDisc(side: Dp, fill: Color, tick: Color, done: () -> Unit) {
    Box(Modifier.size(side).clip(CircleShape).background(fill).clickable(onClick = done), contentAlignment = Alignment.Center) {
        Icon(PcIcons.Tick, "Done", Modifier.size(side * 0.55f), tint = tick)
    }
}

/** The card, its foot 8 above the screen's; its grabber when it goes back down to the bar. */
@Composable
private fun AdjustCardBox(f: CardFrame, k: CardColors, onTall: ((Boolean) -> Unit)?, content: @Composable BoxScope.() -> Unit) {
    val shape = RoundedCornerShape(CardSize.Corner)
    Box(Modifier.offset(f.x, f.y).size(f.width, f.height).shadow(12.dp, shape).clip(shape).background(k.card.copy(alpha = 0.94f)).pointerInput(Unit) { detectTapGestures { } }) {
        if (onTall != null) {
            Box(Modifier.fillMaxWidth().height(CardSize.HeadTop).cardGrab(onTall), contentAlignment = Alignment.Center) {
                Box(Modifier.size(CardSize.GrabberWidth, CardSize.GrabberHeight).clip(CircleShape).background(k.grabber))
            }
        }
        content()
    }
}

/** The card's name (and what to do under it) at the left, Done at the right. */
@Composable
private fun BoxScope.AdjustHeader(title: String, subtitle: String?, k: CardColors, a: AdjustColors, f: CardFrame, done: () -> Unit) {
    Text(
        title, Modifier.padding(start = AdjustSize.TitleX).paddingFromBaseline(top = if (subtitle != null) AdjustSize.TitleBaseline else AdjustSize.TitleBaselineAlone),
        color = k.title, fontSize = 20.sp, fontWeight = FontWeight.Bold, maxLines = 1,
    )
    if (subtitle != null) {
        Text(subtitle, Modifier.padding(start = AdjustSize.TitleX).paddingFromBaseline(top = AdjustSize.SubtitleBaseline), color = LocalPocketColors.current.accent, fontSize = 13.sp, maxLines = 1)
    }
    Box(Modifier.offset(f.width - CardSize.HeadDoneEnd - CardSize.HeadButton, CardSize.HeadTop)) { DoneDisc(CardSize.HeadButton, a.cardDone, a.tick, done) }
}

/** The kinds: a grey track, the chosen one a blue capsule with white words. */
@Composable
private fun AdjustKinds(names: List<String>, chosen: Int, top: Dp, f: CardFrame, a: AdjustColors, onChoose: (Int) -> Unit) {
    val c = LocalPocketColors.current
    Row(
        Modifier.offset(AdjustSize.KindsInset, top).width(f.width - AdjustSize.KindsInset * 2).height(AdjustSize.KindsHeight).clip(CircleShape).background(a.kindsTrack),
    ) {
        names.forEachIndexed { i, n ->
            Box(Modifier.weight(1f).fillMaxSize().padding(horizontal = AdjustSize.KindsPadX, vertical = AdjustSize.KindsPad).clip(CircleShape).background(if (i == chosen) c.accent else Color.Transparent).clickable { onChoose(i) }, contentAlignment = Alignment.Center) {
                Text(n, color = if (i == chosen) c.onAccent else a.kindsText, fontSize = 13.sp, fontWeight = if (i == chosen) FontWeight.SemiBold else FontWeight.Normal, maxLines = 1)
            }
        }
    }
}

/** A card of rows, as the guide's: each [GuideSize.RowPitch] tall with a line between. */
@Composable
private fun RowsCard(top: Dp, f: CardFrame, k: CardColors, rows: List<Dp>, row: @Composable BoxScope.(Int) -> Unit) {
    Column(Modifier.offset(GuideSize.RowsInset, top).width(f.width - GuideSize.RowsInset * 2).clip(RoundedCornerShape(GuideSize.RowsCorner)).background(k.guideGroup)) {
        rows.forEachIndexed { i, h ->
            Box(Modifier.fillMaxWidth().height(h)) {
                if (i > 0) Box(Modifier.padding(horizontal = GuideSize.LineInset).fillMaxWidth().height(GuideSize.Line).background(k.line))
                row(i)
            }
        }
    }
}

/**
 * A slider row: its [name] at the left and its [text] (or the colour at its [right] end) at the
 * right on one baseline, the track under them. [both] runs −1..1 filled from a middle tick; a
 * [track] brush draws the track as colours with a grey thumb. [onLet] when the finger lets go.
 */
@Composable
private fun BoxScope.AdjustSlider(
    name: String, value: Float, text: String, k: CardColors, a: AdjustColors, enabled: Boolean = true, both: Boolean = false, right: String? = null,
    track: Brush? = null, onLet: () -> Unit = {}, onChange: (Float) -> Unit,
) {
    val accent = LocalPocketColors.current.accent
    val change by rememberUpdatedState(onChange)
    val let by rememberUpdatedState(onLet)
    val on by rememberUpdatedState(enabled)
    val twoWays by rememberUpdatedState(both)
    val labelInk = if (enabled) k.label else k.label.copy(alpha = 0.45f)
    val valueInk = if (enabled) k.ink else k.label.copy(alpha = 0.45f)
    Box(
        Modifier.matchParentSize().pointerInput(Unit) {
            awaitEachGesture {
                val down = awaitFirstDown()
                if (!on) return@awaitEachGesture
                val from = GuideSize.TrackStart.toPx()
                val span = (size.width - from - GuideSize.TrackEnd.toPx()).coerceAtLeast(1f)
                fun at(x: Float) = ((x - from) / span).coerceIn(0f, 1f).let { if (twoWays) it * 2f - 1f else it }
                change(at(down.position.x))
                while (true) {
                    val ch = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                    if (!ch.pressed) break
                    change(at(ch.position.x))
                    ch.consume()
                }
                let()
            }
        },
    )
    Text(name, Modifier.padding(start = GuideSize.LabelX).paddingFromBaseline(top = AdjustSize.LabelBaseline), color = labelInk, fontSize = 17.sp, maxLines = 1)
    Text(right ?: text, Modifier.align(Alignment.TopEnd).padding(end = GuideSize.ValueEnd).paddingFromBaseline(top = AdjustSize.LabelBaseline), color = valueInk, fontSize = 16.sp, maxLines = 1)
    Box(
        Modifier.matchParentSize().drawBehind {
            val y = GuideSize.TrackMid.toPx()
            val from = GuideSize.TrackStart.toPx()
            val to = size.width - GuideSize.TrackEnd.toPx()
            val h = GuideSize.TrackHeight.toPx()
            val thumb = Size(GuideSize.ThumbWidth.toPx(), GuideSize.ThumbHeight.toPx())
            val place = if (both) (value.coerceIn(-1f, 1f) + 1f) / 2f else value.coerceIn(0f, 1f)
            val x = from + (to - from - thumb.width) * place
            val mid = x + thumb.width / 2f
            if (track != null) {
                drawRoundRect(track, Offset(from, y - h / 2f), Size(to - from, h), CornerRadius(h / 2f))
            } else {
                drawRoundRect(k.track, Offset(from, y - h / 2f), Size(to - from, h), CornerRadius(h / 2f))
                val centre = from + (to - from) / 2f
                val (l, r) = if (both) minOf(centre, mid) to maxOf(centre, mid) else from to mid
                drawRoundRect(accent.copy(alpha = if (enabled) 1f else 0.45f), Offset(l, y - h / 2f), Size(r - l, h), CornerRadius(h / 2f))
                if (both) drawRect(k.line, Offset(centre - 0.5.dp.toPx(), y - thumb.height / 2f), Size(1.dp.toPx(), thumb.height))
            }
            val ink = if (track != null) a.balanceThumb else accent.copy(alpha = if (enabled) 1f else 0.45f)
            drawRoundRect(Color.Black.copy(alpha = 0.25f), Offset(x - 0.5.dp.toPx(), y - thumb.height / 2f), thumb, CornerRadius(thumb.height / 2f))
            drawRoundRect(ink, Offset(x, y - thumb.height / 2f), thumb, CornerRadius(thumb.height / 2f))
        },
    )
}

/** What each card holds under its header. */
@Composable
private fun AdjustControls(
    vm: PocketViewModel, session: CanvasSession, kind: Adjustment, card: AdjustCardShape, shown: AdjustShown, k: CardColors, a: AdjustColors, f: CardFrame,
    screenHeight: Dp, read: () -> Unit, openModes: () -> Unit,
) {
    val pitch = GuideSize.RowPitch
    val kindsTop = card.kindsTop
    val rowsTop = card.rowsTop
    fun sliders(n: Int) = List(n) { pitch }
    when (kind) {
        Adjustment.HSB -> RowsCard(rowsTop ?: 0.dp, f, k, sliders(3)) { i ->
            val v = shown.hsb.getOrElse(i) { 0.5f }
            AdjustSlider(listOf("Hue", "Saturation", "Brightness")[i], v, percentText(v), k, a) { x ->
                val hsb = List(3) { j -> if (j == i) x else shown.hsb.getOrElse(j) { 0.5f } }
                session.adjustmentHsb(hsb[0], hsb[1], hsb[2])
                read()
            }
        }
        Adjustment.COLOR_BALANCE -> {
            AdjustKinds(adjustKinds(kind), shown.balanceTone.toInt(), kindsTop ?: 0.dp, f, a) { session.adjustmentBalanceTone(it.toUInt()); read() }
            RowsCard(rowsTop ?: 0.dp, f, k, sliders(3)) { i ->
                // the rows top to bottom are blue, green and red against their opposites
                val channel = 2 - i
                val v = shown.balance.getOrElse(shown.balanceTone.toInt() * 3 + channel) { 0.5f }
                val (left, right) = BALANCE_ROWS[i]
                AdjustSlider(left, v, "", k, a, right = right, track = Brush.horizontalGradient(BALANCE_TRACKS[i])) { x -> session.adjustmentBalance(channel.toUInt(), x); read() }
            }
        }
        Adjustment.CURVES -> {
            CurvesGraph(vm, session, shown, a, f, screenHeight, read)
            AdjustKinds(adjustKinds(kind, shown.curveChannels.toInt()), shown.curveChannel.toInt(), kindsTop ?: 0.dp, f, a) { session.adjustmentCurveChannel(it.toUInt()); read() }
        }
        Adjustment.GLITCH -> {
            val g = shown.glitchKind
            AdjustKinds(adjustKinds(kind), GLITCH_KINDS.indexOf(g), kindsTop ?: 0.dp, f, a) { session.adjustmentGlitchKind(GLITCH_KINDS[it]); read() }
            val names = glitchRows(g)
            RowsCard(rowsTop ?: 0.dp, f, k, sliders(names.size)) { i ->
                val both = g == GlitchKind.DIVERGE && i < 3
                val v = shown.glitch.getOrElse(i) { 0f }
                AdjustSlider(names[i], v, if (both) signedPercentText(v) else percentText(v), k, a, both = both) { x -> session.adjustmentGlitchValue(i.toUInt(), x); read() }
            }
        }
        Adjustment.BLOOM -> RowsCard(rowsTop ?: 0.dp, f, k, sliders(3)) { i ->
            val v = shown.bloom.getOrElse(i) { 0f }
            AdjustSlider(listOf("Transition", "Size", "Burn")[i], v, percentText(v), k, a) { x -> session.adjustmentBloomValue(i.toUInt(), x); read() }
        }
        Adjustment.CHROMATIC_ABERRATION -> {
            AdjustKinds(adjustKinds(kind), CHROMA_KINDS.indexOf(shown.chromaKind), kindsTop ?: 0.dp, f, a) { session.adjustmentChromaKind(CHROMA_KINDS[it]); read() }
            val names = if (shown.chromaKind == ChromaticKind.PERSPECTIVE) listOf("Transition", "Fall off") else listOf("Blur", "Transparency")
            RowsCard(rowsTop ?: 0.dp, f, k, sliders(2)) { i ->
                val v = shown.chroma.getOrElse(i) { 0f }
                AdjustSlider(names[i], v, percentText(v), k, a) { x -> session.adjustmentChromaValue(i.toUInt(), x); read() }
            }
        }
        Adjustment.NOISE -> {
            AdjustKinds(adjustKinds(kind), NOISE_KINDS.indexOf(shown.noiseKind), kindsTop ?: 0.dp, f, a) { session.adjustmentNoiseKind(NOISE_KINDS[it]); read() }
            val top = rowsTop ?: 0.dp
            RowsCard(top, f, k, sliders(3) + AdjustSize.SwitchRow) { i ->
                if (i < 3) {
                    val v = shown.noise.getOrElse(i) { 0f }
                    AdjustSlider(listOf("Scale", "Octaves", "Turbulence")[i], v, percentText(v), k, a) { x -> session.adjustmentNoiseValue(i.toUInt(), x); read() }
                } else {
                    Text("Additive", Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = k.ink, fontSize = 17.sp, maxLines = 1)
                    Box(Modifier.align(Alignment.CenterEnd).padding(end = GuideSize.SwitchEnd)) {
                        PocketSwitch(shown.noiseAdded) { session.adjustmentNoiseWays(shown.noiseMulti, it); read() }
                    }
                }
            }
            RowsCard(top + pitch * 3 + AdjustSize.SwitchRow + AdjustSize.ListGap, f, k, List(2) { AdjustSize.ListRow }) { i ->
                val multi = i == 1
                Box(Modifier.matchParentSize().clickable { session.adjustmentNoiseWays(multi, shown.noiseAdded); read() })
                Text(if (multi) "Multi" else "Single", Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = k.ink, fontSize = 17.sp, maxLines = 1)
                if (shown.noiseMulti == multi) {
                    Icon(PcIcons.Tick, null, Modifier.align(Alignment.CenterEnd).padding(end = GuideSize.TickEnd).size(15.dp), tint = LocalPocketColors.current.accent)
                }
            }
        }
        Adjustment.PERSPECTIVE_BLUR ->
            AdjustKinds(adjustKinds(kind), PERSPECTIVE_KINDS.indexOf(shown.perspectiveKind), kindsTop ?: 0.dp, f, a) { session.adjustmentPerspectiveKind(PERSPECTIVE_KINDS[it]); read() }
        Adjustment.HALFTONE ->
            AdjustKinds(adjustKinds(kind), HALFTONE_KINDS.indexOf(shown.halftoneKind), kindsTop ?: 0.dp, f, a) { session.adjustmentHalftoneKind(HALFTONE_KINDS[it]); read() }
        Adjustment.LIQUIFY -> {
            LiquifyButtons(session, shown, k, a, read, openModes)
            RowsCard(rowsTop ?: 0.dp, f, k, sliders(5)) { i ->
                if (i == 0) {
                    // how much of what it did shows: only once it has done something
                    AdjustSlider("Amount", shown.liquifyAmount, percentText(shown.liquifyAmount), k, a, enabled = shown.liquified, onLet = { session.adjustmentLiquifyAmountEnd() }) { x ->
                        session.adjustmentLiquifyAmount(x)
                        read()
                    }
                } else {
                    val v = shown.liquify.getOrElse(i - 1) { 0f }
                    AdjustSlider(listOf("Size", "Pressure", "Distortion", "Momentum")[i - 1], v, percentText(v), k, a) { x -> session.adjustmentLiquifyValue((i - 1).toUInt(), x); read() }
                }
            }
        }
        else -> Unit
    }
}

/** Colour balance's tracks: the colour at the left through grey to the one at the right, as measured. */
val BALANCE_TRACKS = listOf(
    listOf(Color(0xFFFCFD02), Color(0xFF808080), Color(0xFF0605F8)),
    listOf(Color(0xFFFC01FB), Color(0xFF808080), Color(0xFF04FA05)),
    listOf(Color(0xFF01FCFD), Color(0xFF808080), Color(0xFFF80505)),
)

/** Liquify's way (opening its Mode page) and Reset (once it has done something). */
@Composable
private fun LiquifyButtons(session: CanvasSession, shown: AdjustShown, k: CardColors, a: AdjustColors, read: () -> Unit, openModes: () -> Unit) {
    val way = LIQUIFY_WAYS.firstOrNull { it.first == shown.liquifyKind } ?: LIQUIFY_WAYS[0]
    val top = AdjustSize.LiquifyButtonsTop
    Box(
        Modifier.offset(GuideSize.RowsInset, top).size(stretched(AdjustSize.LiquifyWayWidth, LocalWidthExtra.current), AdjustSize.LiquifyButtonHeight).clip(CircleShape).background(a.button).clickable(onClick = openModes),
    ) {
        Icon(liquifyIcon(way.first), null, Modifier.align(Alignment.CenterStart).padding(start = AdjustSize.LiquifyGlyphX).size(27.dp), tint = k.ink)
        Text(way.second, Modifier.align(Alignment.Center), color = k.ink, fontSize = 17.sp, maxLines = 1)
        Icon(PcIcons.ChevronRight, null, Modifier.align(Alignment.CenterEnd).padding(end = AdjustSize.LiquifyChevronEnd).size(16.dp), tint = k.ink)
    }
    val can = shown.liquified
    Box(
        Modifier.offset(stretched(AdjustSize.LiquifyResetX, LocalWidthExtra.current), top).size(AdjustSize.LiquifyResetWidth, AdjustSize.LiquifyButtonHeight).clip(CircleShape).background(a.button)
            .clickable(enabled = can) { session.adjustmentLiquifyReset(); read() },
        contentAlignment = Alignment.Center,
    ) {
        Text("Reset", color = if (can) k.ink else k.ink.copy(alpha = 0.45f), fontSize = 17.sp, maxLines = 1)
    }
}

fun liquifyIcon(kind: LiquifyKind): ImageVector = when (kind) {
    LiquifyKind.PUSH -> PcIcons.LiquifyPush
    LiquifyKind.TWIRL_RIGHT -> PcIcons.LiquifyTwirlRight
    LiquifyKind.TWIRL_LEFT -> PcIcons.LiquifyTwirlLeft
    LiquifyKind.PINCH -> PcIcons.LiquifyPinch
    LiquifyKind.EXPAND -> PcIcons.LiquifyExpand
    LiquifyKind.CRYSTALS -> PcIcons.LiquifyCrystals
    LiquifyKind.EDGE -> PcIcons.LiquifyEdge
    LiquifyKind.RECONSTRUCT -> PcIcons.LiquifyReconstruct
}

/** Liquify Mode: Back and the title, then the ways, the chosen one ticked; a tap picks one and goes back. */
@Composable
private fun BoxScope.LiquifyModes(session: CanvasSession, shown: AdjustShown, k: CardColors, f: CardFrame, read: () -> Unit, back: () -> Unit) {
    val c = LocalPocketColors.current
    Box(Modifier.offset(y = CardSize.HeadTop).fillMaxWidth().height(CardSize.HeadButton)) {
        Box(
            Modifier.offset(x = GuideSize.BackX).size(CardSize.HeadButton).clip(CircleShape).background(k.headCancel).clickable(onClick = back),
            contentAlignment = Alignment.Center,
        ) {
            Icon(PcIcons.ChevronLeft, "Back", Modifier.size(22.dp), tint = k.cross)
        }
        Text("Liquify Mode", Modifier.align(Alignment.Center), color = k.ink, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
    }
    Column(
        Modifier.offset(GuideSize.RowsInset, AdjustSize.ModesTop).width(f.width - GuideSize.RowsInset * 2).clip(RoundedCornerShape(GuideSize.RowsCorner)).background(k.guideGroup)
            .verticalScroll(rememberScrollState()),
    ) {
        LIQUIFY_WAYS.forEachIndexed { i, (way, name) ->
            if (i > 0) Box(Modifier.padding(start = AdjustSize.ModeLabelX).fillMaxWidth().height(GuideSize.Line).background(k.line))
            Box(Modifier.fillMaxWidth().height(AdjustSize.ModeRow).clickable { session.adjustmentLiquifyKind(way); read(); back() }) {
                Box(Modifier.offset(x = AdjustSize.ModeGlyphX).size(AdjustSize.ModeGlyph), contentAlignment = Alignment.Center) {
                    Icon(liquifyIcon(way), null, Modifier.size(26.dp), tint = k.ink)
                }
                Text(name, Modifier.align(Alignment.CenterStart).padding(start = AdjustSize.ModeLabelX), color = k.ink, fontSize = 17.sp, maxLines = 1)
                if (way == shown.liquifyKind) Icon(PcIcons.Tick, null, Modifier.align(Alignment.CenterEnd).padding(end = GuideSize.TickEnd).size(15.dp), tint = c.accent)
            }
        }
    }
}

/**
 * Curves: the graph (quarter lines, the layer's histogram along its foot, the curve, its points); a
 * touch on a point drags it, elsewhere adds one there; a tap on a point offers Delete.
 */
@Composable
private fun CurvesGraph(vm: PocketViewModel, session: CanvasSession, shown: AdjustShown, a: AdjustColors, f: CardFrame, screenHeight: Dp, read: () -> Unit) {
    // the layer as it was when Curves opened, read once
    val histogram by produceState<Histogram?>(null) {
        value = withContext(Dispatchers.IO) {
            runCatching {
                session.layers().firstOrNull { it.current }?.let { l -> session.layerThumbnail(l.id, HISTOGRAM_SIDE) }?.let { channelHistogram(it.rgba) }
            }.getOrNull()
        }
    }
    val channel = shown.curveChannel.toInt()
    val flat = shown.curves.getOrElse(channel) { listOf(0f, 0f, 1f, 1f) }
    val points = List(flat.size / 2) { Offset(flat[it * 2], flat[it * 2 + 1]) }
    val shape = remember(shown) { session.adjustmentCurveShape(channel.toUInt()) }
    val width = f.width - GuideSize.RowsInset * 2
    val density = LocalDensity.current
    val pts by rememberUpdatedState(points)
    val ch by rememberUpdatedState(channel)
    Box(
        Modifier.offset(GuideSize.RowsInset, AdjustSize.GraphTop).size(width, AdjustSize.GraphHeight).clip(RoundedCornerShape(AdjustSize.GraphCorner)).background(a.graph)
            .drawBehind {
                val line = 1.dp.toPx()
                for (q in 1..3) {
                    drawLine(a.graphLine, Offset(size.width * q / 4f, 0f), Offset(size.width * q / 4f, size.height), line)
                    drawLine(a.graphLine, Offset(0f, size.height * q / 4f), Offset(size.width, size.height * q / 4f), line)
                }
                histogram?.let { hg ->
                    HISTOGRAM_COLOURS.forEachIndexed { ch, colour ->
                        val tall = histogramHeights(hg, ch)
                        val path = Path().apply {
                            moveTo(size.width / 255f, size.height)
                            for (v in 1..254) lineTo(size.width * v / 255f, size.height * (1f - tall[v]))
                            lineTo(size.width * 254f / 255f, size.height)
                            close()
                        }
                        drawPath(path, colour)
                    }
                }
                for (i in 1 until shape.size) {
                    val x0 = size.width * (i - 1) / (shape.size - 1).toFloat()
                    val x1 = size.width * i / (shape.size - 1).toFloat()
                    drawLine(a.curve, Offset(x0, (1f - shape[i - 1]) * size.height), Offset(x1, (1f - shape[i]) * size.height), line)
                }
            }
            .pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    val w = size.width.toFloat()
                    val h = size.height.toFloat()
                    fun toCurve(p: Offset) = Offset((p.x / w).coerceIn(0f, 1f), (1f - p.y / h).coerceIn(0f, 1f))
                    val reach = 22.dp.toPx()
                    var index = pts.indexOfFirst { hypot(it.x * w - down.position.x, (1f - it.y) * h - down.position.y) <= reach }
                    val added = index < 0
                    if (added) {
                        val p = toCurve(down.position)
                        index = session.adjustmentCurveAdd(p.x, p.y).toInt()
                        read()
                    }
                    var moved = false
                    while (true) {
                        val c = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                        if (!c.pressed) break
                        if (!moved && (c.position - down.position).getDistance() < viewConfiguration.touchSlop) continue
                        moved = true
                        val p = toCurve(c.position)
                        session.adjustmentCurveMove(index.toUInt(), p.x, p.y)
                        read()
                        c.consume()
                    }
                    if (!moved && !added) {
                        // Delete, under the point (the ends stay)
                        val at = pts.getOrNull(index) ?: return@awaitEachGesture
                        val x = with(density) { (f.x + GuideSize.RowsInset).toPx() + at.x * w }
                        val y = with(density) { (f.y + AdjustSize.GraphTop).toPx() + (1f - at.y) * h }
                        val anchor = with(density) { Anchor(x.toDp(), y.toDp(), x.toDp(), y.toDp()) }
                        val which = index
                        val channelNow = ch
                        vm.menu = glassMenu(listOf(listOf(MenuItem("Delete", danger = true) {
                            session.adjustmentCurveChannel(channelNow.toUInt())
                            session.adjustmentCurveDelete(which.toUInt())
                            read()
                        })), anchor, screenHeight)
                    }
                }
            },
    )
    // the points over the graph, the ends at its corners unclipped
    Canvas(Modifier.offset(GuideSize.RowsInset, AdjustSize.GraphTop).size(width, AdjustSize.GraphHeight)) {
        val r = AdjustSize.Point.toPx() / 2f
        for (p in points) {
            val at = Offset(p.x * size.width, (1f - p.y) * size.height)
            drawCircle(Color.White, r + 1.5.dp.toPx(), at)
            drawCircle(a.point, r, at)
        }
    }
}

/**
 * Gradient Map's library: its name, Add and Done, then the gradients in a strip, the chosen one
 * larger and in the middle; a tap maps by another, Add makes a new one after it and maps by that.
 */
@Composable
private fun GradientLibrary(vm: PocketViewModel, session: CanvasSession, shown: AdjustShown, a: AdjustColors, screenHeight: Dp, read: () -> Unit, done: () -> Unit) {
    var made by remember { mutableIntStateOf(0) }
    val list = remember(made, vm.revision) { vm.gradients.list() }
    val chosen = shown.gradient.toInt().coerceIn(0, (list.size - 1).coerceAtLeast(0))
    val k = cardColors()
    val shape = RoundedCornerShape(CardSize.Corner)
    Box(
        Modifier.offset(AdjustSize.LibraryInset, screenHeight - AdjustSize.LibraryBottom - AdjustSize.LibraryHeight).size(stretched(AdjustSize.LibraryWidth, LocalWidthExtra.current), AdjustSize.LibraryHeight)
            .shadow(12.dp, shape).clip(shape).background(a.library).pointerInput(Unit) { detectTapGestures { } },
    ) {
        Text("Gradient Library", Modifier.padding(start = AdjustSize.LibraryTitleX).paddingFromBaseline(top = AdjustSize.LibraryTitleBaseline), color = k.ink, fontSize = 20.sp, fontWeight = FontWeight.Bold, maxLines = 1)
        Text(ADJUST_HINT, Modifier.padding(start = AdjustSize.LibraryTitleX).paddingFromBaseline(top = AdjustSize.LibrarySubtitleBaseline), color = LocalPocketColors.current.accent, fontSize = 14.sp, maxLines = 1)
        Box(Modifier.offset(stretched(AdjustSize.LibraryAddX, LocalWidthExtra.current), AdjustSize.LibraryButtonTop)) {
            Box(
                Modifier.size(AdjustSize.LibraryButton).clip(CircleShape).background(a.libraryButton).clickable {
                    val i = vm.gradients.addAfter(chosen.toUInt())
                    session.adjustmentGradient(i)
                    made++
                    read()
                },
                contentAlignment = Alignment.Center,
            ) {
                Icon(PcIcons.Add, "Add", Modifier.size(22.dp), tint = k.ink)
            }
        }
        Box(Modifier.offset(stretched(AdjustSize.LibraryDoneX, LocalWidthExtra.current), AdjustSize.LibraryButtonTop)) { DoneDisc(AdjustSize.LibraryButton, a.libraryButton, k.ink, done) }
        val state = rememberLazyListState()
        LaunchedEffect(chosen, list.size) { if (list.isNotEmpty()) state.animateScrollToItem(chosen) }
        LazyRow(
            Modifier.offset(AdjustSize.StripX, AdjustSize.StripTop).size(stretched(AdjustSize.StripWidth, LocalWidthExtra.current), AdjustSize.StripHeight).clip(RoundedCornerShape(16.dp)).background(a.strip),
            state = state,
            contentPadding = PaddingValues(horizontal = (stretched(AdjustSize.StripWidth, LocalWidthExtra.current) - AdjustSize.Chosen.width.dp) / 2),
            horizontalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(AdjustSize.GradientGap),
            verticalAlignment = Alignment.Top,
        ) {
            itemsIndexed(list) { i, g ->
                val big = i == chosen
                val s = if (big) AdjustSize.Chosen else AdjustSize.Other
                Box(Modifier.width(s.width.dp).height(AdjustSize.GradientFoot)) {
                    GradientCard(g, s, a, Modifier.align(Alignment.BottomStart)) { session.adjustmentGradient(i.toUInt()); read() }
                }
            }
        }
    }
}

/** A gradient's card: its name, the gradient in a band along its foot. */
@Composable
private fun GradientCard(g: GradientInfo, s: Size, a: AdjustColors, modifier: Modifier, onTap: () -> Unit) {
    Box(modifier.size(s.width.dp, s.height.dp).clip(RoundedCornerShape(12.dp)).background(a.gradientCard).clickable(onClick = onTap)) {
        Text(g.name, Modifier.align(Alignment.CenterStart).padding(start = AdjustSize.GradientNameX, bottom = AdjustSize.GradientBand), color = a.gradientName, fontSize = 15.sp, maxLines = 1)
        Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(AdjustSize.GradientBand).background(gradientBrush(g)))
    }
}

/** A gradient as a brush from its left end to its right. */
fun gradientBrush(g: GradientInfo): Brush {
    val stops = g.stops.sortedBy { it.position }.map { it.position.coerceIn(0f, 1f) to Color(0xFF000000L or it.rgb.toLong()) }
    return when (stops.size) {
        0 -> Brush.horizontalGradient(listOf(Color.Black, Color.White))
        1 -> Brush.horizontalGradient(listOf(stops[0].second, stops[0].second))
        else -> Brush.horizontalGradient(*stops.toTypedArray())
    }
}

/**
 * The pucks on the canvas: Perspective Blur's (with its arrow, directional), Clone's source and
 * Chromatic Aberration's middle ([chroma], window pixels).
 */
@Composable
private fun Pucks(shown: AdjustShown, chroma: Offset?) {
    val perspective = shown.perspectivePuck?.takeIf { it.size == 4 }
    val clone = shown.clonePuck?.takeIf { it.size >= 2 }
    if (perspective == null && clone == null && chroma == null) return
    val directional = shown.perspectiveKind == PerspectiveKind.DIRECTIONAL
    Canvas(Modifier.fillMaxSize()) {
        fun puck(at: Offset) {
            val r = AdjustSize.Puck.toPx() / 2f
            drawCircle(Color.White.copy(alpha = 0.55f), r, at)
            drawCircle(Color.Black.copy(alpha = 0.25f), r, at, style = Stroke(1.dp.toPx()))
            drawCircle(Color(0xFF393939), AdjustSize.PuckDot.toPx() / 2f, at)
        }
        if (perspective != null) {
            val at = Offset(perspective[0], perspective[1])
            if (directional) drawLine(Color.White.copy(alpha = 0.8f), at, Offset(perspective[2], perspective[3]), 2.dp.toPx())
            puck(at)
        }
        if (clone != null) puck(Offset(clone[0], clone[1]))
        if (chroma != null) puck(chroma)
    }
}
