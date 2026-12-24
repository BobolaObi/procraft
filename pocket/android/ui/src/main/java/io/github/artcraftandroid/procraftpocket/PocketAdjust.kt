package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.localized
import io.github.artcraftandroid.procraft.tr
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
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.paddingFromBaseline
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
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
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.foundation.border
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.AdjustShown
import io.github.artcraftandroid.procraft.core.Adjustment
import io.github.artcraftandroid.procraft.core.ColourWheelSide
import io.github.artcraftandroid.procraft.core.PluginControl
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
import androidx.compose.ui.platform.LocalView
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.foundation.text.selection.LocalTextSelectionColors
import androidx.compose.foundation.text.selection.TextSelectionColors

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

    // its strip of gradients: 12 in, 69 under the top, 334 × 83; the chosen card 126 × 72.3 (4 under
    // the strip's top), the others 109 × 62, all ending 76.3 under it, 6 apart; names 17 semibold at
    // 11 in, the gradient a band at the card's foot (14.3 on the chosen one, 12.3 on the others)
    val StripX = 12.dp
    val StripTop = 69.dp
    val StripWidth = 334.dp
    val StripHeight = 83.dp
    val Chosen = Size(126f, 72.3f)
    val Other = Size(109f, 62f)
    val GradientFoot = 76.3.dp
    val GradientGap = 6.dp
    val GradientNameX = 11.dp
    val GradientBand = 14.3.dp
    val OtherBand = 12.3.dp
    val LibraryEdge = 0.3.dp

    // the editor, in the same card: an inner card 12.3 in, 68 down, 333.4 × 82, corners 14: the name
    // (15) in a field 38 tall 13.7 in, the gradient a bar 44 tall under it; stops 40 across (a 2
    // ring round a 36 fill), 44 while a finger is on one (the bar's height), their middles 22 in
    // from the bar's ends at its ends
    val EditorX = 12.3.dp
    val EditorTop = 68.dp
    val EditorWidth = 333.4.dp
    val EditorCorner = 14.dp
    val NameHeight = 38.dp
    val NameX = 13.7.dp
    val Bar = 44.dp
    val Stop = 40.dp
    val StopPressed = 44.dp
    val StopRing = 2.dp
    val StopEnd = 22.dp

    // a held stop's Delete: one glass row (254 × 66) centred on the stop, kept 12 from the screen's
    // sides, its foot 16 over the bar's top (748 over 764: 18 over the stop's circle)
    val StopMenuMargin = 12.dp
    val StopMenuAbove = 16.dp

    // a held gradient card's menu (Delete, Duplicate: 254 × 96) centred over the card, its foot 8
    // over the card's top (722 over 730)
    val CardMenuAbove = 8.dp

    // the name tapped: the card rises to stand 22.6 over the keyboard's top
    val OverKeyboard = 22.6.dp

    // a stop's colours: a popover at the screen's left, 260 × 340, its foot 22 over the bar's top
    // (741 over 763: its top 256 over the library's), corners 22; "Colors" (bold 22) 19 in on a
    // baseline 25 down; the disc 239 across, 10.3 in, 47.7 down; the tabs icons alone, 52 × 52 from
    // the left, 293 down; an arrow down from its foot to the stop, 32 across and 15.5 tall, its tip round
    val PopWidth = 260.dp
    val PopHeight = 340.dp
    val PopAbove = 256.dp
    val ArrowWidth = 32.dp
    val ArrowHeight = 15.5.dp
    val PopCorner = 22.dp
    val PopTitleX = 19.dp
    val PopTitleBaseline = 25.dp
    val PopDiscX = 10.3.dp
    val PopDiscTop = 47.7.dp
    val PopDisc = 239.dp
    val PopTabsTop = 293.dp
    val PopTab = 52.dp

    // the pucks on the canvas: 45 across, a dot 6 in the middle
    val Puck = 45.dp
    val PuckDot = 6.dp

    /** Clone's source: a clear ring 60 across (to its stroke's middle), its stroke 1.3 with a soft edge. */
    val ClonePuck = 60.dp
    val CloneStroke = 1.3.dp
}

/** Whether a shown pixel is light (its luma at least half): Clone's ring is black over it, white over a dark one. */
private fun lightPixel(r: Int, g: Int, b: Int): Boolean = 0.2126f * r + 0.7152f * g + 0.0722f * b >= 0.5f * 255f

/** How much Clone's ring's soft edge covers. */
const val CLONE_SOFT_ALPHA = 0.25f

/** The side of the window read round Clone's ring of [radius] with a soft edge [soft] wide (pixels): the ring and a pixel more. */
fun cloneRingSide(radius: Float, soft: Float): Int = kotlin.math.ceil(2f * (radius + soft / 2f) + 4f).toInt()

/**
 * Clone's ring over [window], the [side] × [side] RGBA pixels shown round its middle (rows top to
 * bottom): pixel by pixel black over a light pixel and white over a dark one, as the phone's is,
 * so a ring half over a dark stroke stays seen over the light around it. [radius] to its stroke's
 * middle, the stroke [stroke] wide with a soft edge [soft] wide (pixels). ARGB, clear off the ring.
 */
fun cloneRingPixels(window: ByteArray, side: Int, radius: Float, stroke: Float, soft: Float): IntArray {
    val out = IntArray(side * side)
    val mid = side / 2f
    for (y in 0 until side) {
        for (x in 0 until side) {
            val d = kotlin.math.abs(hypot(x + 0.5f - mid, y + 0.5f - mid) - radius)
            val line = (stroke / 2f + 0.5f - d).coerceIn(0f, 1f)
            val edge = (soft / 2f + 0.5f - d).coerceIn(0f, 1f) * CLONE_SOFT_ALPHA
            val a = line + (1f - line) * edge
            if (a <= 0f) continue
            val i = (y * side + x) * 4
            val light = i + 2 >= window.size ||
                lightPixel(window[i].toInt() and 255, window[i + 1].toInt() and 255, window[i + 2].toInt() and 255)
            out[y * side + x] = ((a * 255f).roundToInt() shl 24) or (if (light) 0x000000 else 0xFFFFFF)
        }
    }
    return out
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

/** A plugin filter's rows: a slider as tall as the app's own, a switch as Noise's Additive; a filter has no other control. */
fun pluginFilterRows(controls: List<PluginControl>): List<Dp> = controls.mapNotNull {
    when (it) {
        is PluginControl.Slider -> GuideSize.RowPitch
        is PluginControl.Switch -> AdjustSize.SwitchRow
        else -> null
    }
}

/** A plugin filter's card: its name alone at the top and its rows under it, placed as HSB's, as tall as they need. */
fun pluginFilterCard(controls: List<PluginControl>): AdjustCardShape {
    val hsb = adjustCard(Adjustment.HSB) ?: AdjustCardShape(308.5.dp, false, rowsTop = 70.8.dp)
    val top = hsb.rowsTop ?: 70.8.dp
    val foot = hsb.height - top - GuideSize.RowPitch * 3
    return AdjustCardShape(top + pluginFilterRows(controls).fold(0.dp) { sum, h -> sum + h } + foot, false, rowsTop = top)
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
val ADJUST_HINT get() = tr("Slide on the canvas to adjust")

/** What Clone's bar says: where it copies from stays put once its puck is held. */
val CLONE_HINT get() = tr("Hold the puck to keep where it copies from")

/** Whether a bar's [subtitle] is grey (Clone's, as measured), not blue as the others' are. */
fun adjustSubtitleGrey(subtitle: String?): Boolean = subtitle == CLONE_HINT

/** The card's kinds, in order. */
fun adjustKinds(a: Adjustment, curveChannels: Int = 4): List<String> = when (a) {
    Adjustment.COLOR_BALANCE -> listOf(tr("Shadows"), tr("Midtones"), tr("Highlights"))
    Adjustment.CURVES -> listOf(tr("Gamma"), tr("Red"), tr("Green"), tr("Blue"), tr("Alpha")).take(curveChannels.coerceIn(1, 5))
    Adjustment.GLITCH -> listOf(tr("Artifact"), tr("Wave"), tr("Signal"), tr("Diverge"))
    Adjustment.CHROMATIC_ABERRATION -> listOf(tr("Perspective"), tr("Displace"))
    Adjustment.NOISE -> listOf(tr("Clouds"), tr("Billows"), tr("Ridges"))
    Adjustment.PERSPECTIVE_BLUR -> listOf(tr("Positional"), tr("Directional"))
    Adjustment.HALFTONE -> listOf(tr("Full Color"), tr("Screen Print"), tr("Newspaper"))
    else -> emptyList()
}

val GLITCH_KINDS = listOf(GlitchKind.ARTIFACT, GlitchKind.WAVE, GlitchKind.SIGNAL, GlitchKind.DIVERGE)
val NOISE_KINDS = listOf(NoiseKind.CLOUDS, NoiseKind.BILLOWS, NoiseKind.RIDGES)
val CHROMA_KINDS = listOf(ChromaticKind.PERSPECTIVE, ChromaticKind.DISPLACE)
val PERSPECTIVE_KINDS = listOf(PerspectiveKind.POSITIONAL, PerspectiveKind.DIRECTIONAL)
val HALFTONE_KINDS = listOf(HalftoneKind.FULL_COLOR, HalftoneKind.SCREEN_PRINT, HalftoneKind.NEWSPAPER)

/** A glitch kind's sliders (Diverge's shifts run both ways). */
fun glitchRows(kind: GlitchKind): List<String> = when (kind) {
    GlitchKind.ARTIFACT, GlitchKind.SIGNAL -> listOf(tr("Amount"), tr("Block Size"), tr("Zoom"))
    GlitchKind.WAVE -> listOf(tr("Amplitude"), tr("Frequency"), tr("Zoom"))
    GlitchKind.DIVERGE -> listOf(tr("Red shift"), tr("Green shift"), tr("Blue shift"), tr("Zoom"))
}

/** Colour balance's rows: the colour at each end. */
val BALANCE_ROWS by localized { listOf(tr("Yellow") to tr("Blue"), tr("Magenta") to tr("Green"), tr("Cyan") to tr("Red")) }

/** The ways Liquify works, in its Mode page's order. */
val LIQUIFY_WAYS by localized { listOf(
    LiquifyKind.PUSH to tr("Push"), LiquifyKind.TWIRL_RIGHT to tr("Twirl Right"), LiquifyKind.TWIRL_LEFT to tr("Twirl Left"),
    LiquifyKind.PINCH to tr("Pinch"), LiquifyKind.EXPAND to tr("Expand"), LiquifyKind.CRYSTALS to tr("Crystals"),
    LiquifyKind.EDGE to tr("Edge"), LiquifyKind.RECONSTRUCT to tr("Reconstruct"),
) }

/** A both-ways value (−1..1) as the card shows it: "None" at nothing, else a signed percentage. */
fun signedPercentText(v: Float): String {
    val p = (v.coerceIn(-1f, 1f) * 100f).roundToInt()
    return if (p == 0) tr("None") else "$p%"
}

/**
 * Gradient Map's library, editor and a stop's colours on the dark interface, as measured (g00,
 * g01-g07): a near-black card with a lighter rim, grey words, darker round buttons, the row's track
 * and the editor's name area #303030, the gradients on near-black cards.
 */
object GradientDark {
    val Card = Color(0xFF1F1F1F)
    /** ~1 pt: #525251-#606160 along the top, #6D6E6D down the left. */
    val Rim = Color(0xFF5F5F5F)
    val Title = Color(0xFFC0C0C0)
    val Button = Color(0xFF1B1B1B)
    val Glyph = Color(0xFFC4C4C4)
    val Track = Color(0xFF303030)
    val GradientCard = Color(0xFF141414)
    val Name = Color(0xFFC0C0C0)
    /** A stop's colours: the popover, its title, the tab bar along its foot, the chosen tab's capsule and the other tabs' glyphs. */
    val Pop = Color(0xFF3C3C3C)
    val PopTitle = Color(0xFFC4C4C4)
    val PopTabs = Color(0xFF1F2122)
    val PopTabChosen = Color(0xFF323232)
    val PopGlyph = Color(0xFFC3C3C3)
}

/** The adjustments' own colours: the light ones as measured, the dark ones the cards' own (Gradient Map's measured, [GradientDark]). */
data class AdjustColors(val kindsTrack: Color, val kindsText: Color, val barDone: Color, val cardDone: Color, val tick: Color, val button: Color, val graph: Color, val graphLine: Color, val curve: Color, val point: Color, val balanceThumb: Color, val library: Color, val libraryButton: Color, val strip: Color, val gradientCard: Color, val gradientName: Color)

val AdjustLight = AdjustColors(
    kindsTrack = Color(0xFFE8E8EA), kindsText = Color(0xFF393939), barDone = Color(0xFFE7E9EA), cardDone = Color(0xFFEFEFEF), tick = Color(0xFF151718),
    button = Color(0xFFE4E4E4), graph = Color(0xFFE2E2E2), graphLine = Color(0xFFF8F8F8), curve = Color(0xFF000000), point = Color(0xFF116FE0),
    balanceThumb = Color(0xFF888989), library = Color(0xFFF7F7F7), libraryButton = Color(0xFFFAFAFA), strip = Color(0xFFE5E5E5),
    gradientCard = Color(0xFFF9F9F9), gradientName = Color(0xFF565756),
)

val AdjustDark = AdjustColors(
    kindsTrack = Color(0xFF2A2A2A), kindsText = Color(0xFFD2D2D2), barDone = Color(0xFF3A3A3A), cardDone = Color(0xFF3A3A3A), tick = Color(0xFFD2D2D2),
    button = Color(0xFF2A2A2A), graph = Color(0xFF2A2A2A), graphLine = Color(0xFF3A3A3A), curve = Color(0xFFFFFFFF), point = Color(0xFF0076FD),
    balanceThumb = Color(0xFF8E8E93), library = GradientDark.Card, libraryButton = GradientDark.Button, strip = GradientDark.Track,
    gradientCard = GradientDark.GradientCard, gradientName = GradientDark.Name,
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
    val title = if (kind == Adjustment.HSB) "HSB" else shown.plugin?.name ?: name
    // the bar pulls up into the card, and the card's grabber lets it back down
    val pull: ((Boolean) -> Unit)? = { up: Boolean -> tall = up }.takeIf { adjustPullsUp(kind) }
    // Chromatic Aberration's Perspective spreads from the canvas's middle: its puck sits there
    val chroma = if (kind == Adjustment.CHROMATIC_ABERRATION && shown.chromaKind == ChromaticKind.PERSPECTIVE) {
        remember(vm.viewTick, vm.revision) { session.info().let { canvasMiddle(session.viewMatrix(), it.width.toInt(), it.height.toInt()) } }
    } else {
        null
    }
    // Clone's ring, drawn pixel by pixel over what is shown under it
    val density = LocalDensity.current
    val (ringRadius, ringStroke, ringSoft) = with(density) { Triple(AdjustSize.ClonePuck.toPx() / 2f, AdjustSize.CloneStroke.toPx(), AdjustSize.CloneStroke.toPx() * 2.3f) }
    val ring = shown.clonePuck?.takeIf { it.size >= 2 }?.let { at ->
        produceState<androidx.compose.ui.graphics.ImageBitmap?>(null, at[0], at[1], vm.revision) {
            value = withContext(Dispatchers.Default) {
                runCatching {
                    session.pick(at[0], at[1], cloneRingSide(ringRadius, ringSoft).toUInt())?.let { p ->
                        val n = p.side.toInt()
                        val argb = cloneRingPixels(p.pixels, n, ringRadius, ringStroke, ringSoft)
                        android.graphics.Bitmap.createBitmap(argb, n, n, android.graphics.Bitmap.Config.ARGB_8888).asImageBitmap()
                    }
                }.getOrNull()
            } ?: value
        }.value
    }
    // Clone's source locked or let go (held on it) shows nothing: a tap of the haptics tells it
    val haptics = LocalHapticFeedback.current
    val locked = shown.cloneLocked
    val lockSeen = remember { mutableStateOf(locked) }
    LaunchedEffect(locked) {
        if (locked != lockSeen.value) {
            lockSeen.value = locked
            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
        }
    }
    BoxWithConstraints(Modifier.fillMaxSize()) {
        Pucks(shown, chroma, ring)
        val card = if (kind == Adjustment.PLUGIN) pluginFilterCard(shown.plugin?.controls.orEmpty()) else adjustCard(kind)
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

/**
 * An adjustment's bar on the dark interface, as measured on Clone's (cl1, the same as QuickShape's):
 * #262626 glass with a 1-pt lighter rim (#3B3B3B), the name #F3F3F3, what to do #BDBDBD, Done a
 * #212121 disc with a #F3F3F3 tick.
 */
object AdjustBarDark {
    val Fill = Color(0xFF262626)
    val Rim = Color(0xFF3B3B3B)
    val RimWidth = 1.dp
    val Title = Color(0xFFF3F3F3)
    val Subtitle = Color(0xFFBDBDBD)
    val Done = Color(0xFF212121)
    val Tick = Color(0xFFF3F3F3)
}

/** The bar: the name (and what to do) at the left, Done at the right; a grabber when it pulls up. */
@Composable
private fun AdjustBar(title: String, subtitle: String?, k: CardColors, a: AdjustColors, f: CardFrame, onTall: ((Boolean) -> Unit)?, done: () -> Unit) {
    val light = LocalPocketColors.current.light
    val d = AdjustBarDark
    Box(
        Modifier.offset(f.x, f.y).size(f.width, f.height).shadow(10.dp, CircleShape).clip(CircleShape).background(if (light) k.card else d.Fill)
            .then(if (light) Modifier else Modifier.border(d.RimWidth, d.Rim, CircleShape))
            .then(if (onTall != null) Modifier.cardGrab(onTall).pointerInput(Unit) { detectTapGestures { onTall(true) } } else Modifier.pointerInput(Unit) { detectTapGestures { } }),
    ) {
        Text(
            title, Modifier.padding(start = CardSize.BarTitleX).paddingFromBaseline(top = if (subtitle != null) AdjustSize.BarTitleBaseline else AdjustSize.BarTitleBaselineAlone),
            color = if (light) k.title else d.Title, fontSize = 17.sp, fontWeight = FontWeight.Bold, maxLines = 1,
        )
        if (subtitle != null) {
            val c = LocalPocketColors.current
            val tint = when {
                !adjustSubtitleGrey(subtitle) -> c.accent
                c.light -> Color(0xFF6E6E70)
                else -> d.Subtitle
            }
            Text(subtitle, Modifier.padding(start = CardSize.BarTitleX).paddingFromBaseline(top = AdjustSize.BarSubtitleBaseline), color = tint, fontSize = 13.sp, maxLines = 1)
        }
        Box(Modifier.offset(f.width - AdjustSize.BarDoneCentreEnd - AdjustSize.BarDone / 2, (f.height - AdjustSize.BarDone) / 2)) {
            DoneDisc(AdjustSize.BarDone, if (light) a.barDone else d.Done, if (light) a.tick else d.Tick, done)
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
        Icon(PcIcons.Tick, tr("Done"), Modifier.size(side * 0.55f), tint = tick)
    }
}

/** The card, its foot 8 above the screen's; its grabber when it goes back down to the bar. */
@Composable
private fun AdjustCardBox(f: CardFrame, k: CardColors, onTall: ((Boolean) -> Unit)?, content: @Composable BoxScope.() -> Unit) {
    val shape = SmoothCornerShape(CardSize.Corner)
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
        color = k.title, fontSize = 20.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1,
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
    Column(Modifier.offset(GuideSize.RowsInset, top).width(f.width - GuideSize.RowsInset * 2).clip(SmoothCornerShape(GuideSize.RowsCorner)).background(k.guideGroup)) {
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
            AdjustSlider(listOf(tr("Hue"), tr("Saturation"), tr("Brightness"))[i], v, percentText(v), k, a) { x ->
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
            AdjustSlider(listOf(tr("Transition"), tr("Size"), tr("Burn"))[i], v, percentText(v), k, a) { x -> session.adjustmentBloomValue(i.toUInt(), x); read() }
        }
        Adjustment.CHROMATIC_ABERRATION -> {
            AdjustKinds(adjustKinds(kind), CHROMA_KINDS.indexOf(shown.chromaKind), kindsTop ?: 0.dp, f, a) { session.adjustmentChromaKind(CHROMA_KINDS[it]); read() }
            val names = if (shown.chromaKind == ChromaticKind.PERSPECTIVE) listOf(tr("Transition"), tr("Fall off")) else listOf(tr("Blur"), tr("Transparency"))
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
                    AdjustSlider(listOf(tr("Scale"), tr("Octaves"), tr("Turbulence"))[i], v, percentText(v), k, a) { x -> session.adjustmentNoiseValue(i.toUInt(), x); read() }
                } else {
                    Text(tr("Additive"), Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = k.ink, fontSize = 17.sp, maxLines = 1)
                    Box(Modifier.align(Alignment.CenterEnd).padding(end = GuideSize.SwitchEnd)) {
                        PocketSwitch(shown.noiseAdded) { session.adjustmentNoiseWays(shown.noiseMulti, it); read() }
                    }
                }
            }
            RowsCard(top + pitch * 3 + AdjustSize.SwitchRow + AdjustSize.ListGap, f, k, List(2) { AdjustSize.ListRow }) { i ->
                val multi = i == 1
                Box(Modifier.matchParentSize().clickable { session.adjustmentNoiseWays(multi, shown.noiseAdded); read() })
                Text(if (multi) tr("Multi") else tr("Single"), Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = k.ink, fontSize = 17.sp, maxLines = 1)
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
                    AdjustSlider(tr("Amount"), shown.liquifyAmount, percentText(shown.liquifyAmount), k, a, enabled = shown.liquified, onLet = { session.adjustmentLiquifyAmountEnd() }) { x ->
                        session.adjustmentLiquifyAmount(x)
                        read()
                    }
                } else {
                    val v = shown.liquify.getOrElse(i - 1) { 0f }
                    AdjustSlider(listOf(tr("Size"), tr("Pressure"), tr("Distortion"), tr("Momentum"))[i - 1], v, percentText(v), k, a) { x -> session.adjustmentLiquifyValue((i - 1).toUInt(), x); read() }
                }
            }
        }
        Adjustment.PLUGIN -> {
            // the filter's sliders and switches as its file lists them, each going in as it changes
            val controls = shown.plugin?.controls.orEmpty().filter { it is PluginControl.Slider || it is PluginControl.Switch }
            RowsCard(rowsTop ?: 0.dp, f, k, pluginFilterRows(controls)) { i ->
                when (val c = controls.getOrNull(i)) {
                    is PluginControl.Slider -> {
                        val s = c.control
                        AdjustSlider(
                            s.label, sliderFraction(s.least, s.most, s.value), sliderText(s.value, s.step), k, a,
                            // a filter too slow to follow the finger redraws as it lets go
                            onLet = { session.pluginFilterSlider(s.key, s.value, true) },
                        ) { x -> session.pluginFilterSlider(s.key, sliderValueAt(s.least, s.most, s.step, x), false); read() }
                    }
                    is PluginControl.Switch -> {
                        val s = c.control
                        Text(s.label, Modifier.align(Alignment.CenterStart).padding(start = GuideSize.LabelX), color = k.ink, fontSize = 17.sp, maxLines = 1)
                        Box(Modifier.align(Alignment.CenterEnd).padding(end = GuideSize.SwitchEnd)) {
                            PocketSwitch(s.on) { session.pluginFilterSwitch(s.key, it); read() }
                        }
                    }
                    else -> Unit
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
        Text(tr("Reset"), color = if (can) k.ink else k.ink.copy(alpha = 0.45f), fontSize = 17.sp, maxLines = 1)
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

/**
 * How tall Liquify Mode's ways may stand on a card [f]: to the Drawing Guide's rows' margin above its
 * foot, scrolling inside where a short (turned) screen leaves the card less than its height.
 */
fun liquifyModesRoom(f: CardFrame): Dp = (f.height - AdjustSize.ModesTop - GuideSize.RowsBottom).coerceAtLeast(0.dp)

/** Liquify Mode: Back and the title, then the ways, the chosen one ticked; a tap picks one and goes back. */
@Composable
private fun BoxScope.LiquifyModes(session: CanvasSession, shown: AdjustShown, k: CardColors, f: CardFrame, read: () -> Unit, back: () -> Unit) {
    val c = LocalPocketColors.current
    Box(Modifier.offset(y = CardSize.HeadTop).fillMaxWidth().height(CardSize.HeadButton)) {
        Box(
            Modifier.offset(x = GuideSize.BackX).size(CardSize.HeadButton).clip(CircleShape).background(k.headCancel).clickable(onClick = back),
            contentAlignment = Alignment.Center,
        ) {
            Icon(PcIcons.ChevronLeft, tr("Back"), Modifier.size(22.dp), tint = k.cross)
        }
        Text(tr("Liquify Mode"), Modifier.align(Alignment.Center), color = k.ink, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
    }
    Column(
        Modifier.offset(GuideSize.RowsInset, AdjustSize.ModesTop).width(f.width - GuideSize.RowsInset * 2).heightIn(max = liquifyModesRoom(f))
            .clip(SmoothCornerShape(GuideSize.RowsCorner)).background(k.guideGroup).verticalScroll(rememberScrollState()),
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
        Modifier.offset(GuideSize.RowsInset, AdjustSize.GraphTop).size(width, AdjustSize.GraphHeight).clip(SmoothCornerShape(AdjustSize.GraphCorner)).background(a.graph)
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
                        vm.menu = glassMenu(listOf(listOf(MenuItem(tr("Delete"), danger = true) {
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
 * A gradient stop's ring for its colour [rgb]: black, but light (#E2E2E2) on a stop near black, so
 * it shows (as measured: black on white, grey and navy #08215A stops, light on a black one).
 */
fun stopRing(rgb: Int): Color {
    fun lin(v: Int): Double = (v / 255.0).let { if (it <= 0.04045) it / 12.92 else Math.pow((it + 0.055) / 1.055, 2.4) }
    val y = 0.2126 * lin(rgb shr 16 and 0xFF) + 0.7152 * lin(rgb shr 8 and 0xFF) + 0.0722 * lin(rgb and 0xFF)
    return if (y < 0.01) Color(0xFFE2E2E2) else Color.Black
}

/** Where a stop at [position] (0..1) is centred along a [width]-wide gradient bar. */
fun stopCentre(position: Float, width: Dp = AdjustSize.EditorWidth): Dp {
    val a = AdjustSize
    return a.StopEnd + (width - a.StopEnd * 2) * position.coerceIn(0f, 1f)
}

/** The position (0..1) a touch [x] along a [width]-wide gradient bar stands for. */
fun stopPosition(x: Dp, width: Dp = AdjustSize.EditorWidth): Float {
    val a = AdjustSize
    val travel = width - a.StopEnd * 2
    return if (travel <= 0.dp) 0f else ((x - a.StopEnd) / travel).coerceIn(0f, 1f)
}

/** The stop a touch [x] along a [width]-wide bar lands on (within a pressed stop's half width), the nearest first; null for none. */
fun stopAt(x: Dp, positions: List<Float>, width: Dp = AdjustSize.EditorWidth): Int? =
    positions.indices.filter { (stopCentre(positions[it], width) - x).value.let { d -> kotlin.math.abs(d) <= AdjustSize.StopPressed.value / 2 } }
        .minByOrNull { kotlin.math.abs((stopCentre(positions[it], width) - x).value) }

/** A stop drawn across: 44 while a finger is on it, else 40 (as measured). */
fun stopDiameter(pressed: Boolean): Dp = if (pressed) AdjustSize.StopPressed else AdjustSize.Stop

/** Whether a held stop offers Delete: only with three stops or more (with two, holding one shows nothing). */
fun stopDeletable(stops: Int): Boolean = stops >= 3

/** Where a held stop's Delete menu (one glass row) opens: centred on the stop at [stopX], 12 in from the screen's sides at most, its foot 16 over the bar's top [barTop]. */
fun stopMenuOrigin(stopX: Dp, barTop: Dp, screenWidth: Dp): Pair<Dp, Dp> {
    val w = MenuSize.GlassWidth
    val m = AdjustSize.StopMenuMargin
    val x = (stopX - w / 2).coerceAtMost(screenWidth - m - w).coerceAtLeast(m)
    return x to barTop - AdjustSize.StopMenuAbove - glassMenuHeight(listOf(1))
}

/** Where a held gradient card's menu (Delete, Duplicate) opens: centred over the card ([centreX], its top [cardTop]), on the screen. */
fun gradientCardMenuOrigin(centreX: Dp, cardTop: Dp, screenWidth: Dp): Pair<Dp, Dp> {
    val w = MenuSize.GlassWidth
    val m = AdjustSize.StopMenuMargin
    val x = (centreX - w / 2).coerceAtMost(screenWidth - m - w).coerceAtLeast(m)
    return x to cardTop - AdjustSize.CardMenuAbove - glassMenuHeight(listOf(2))
}

/** A held gradient card's rows: Delete (red; none when it is the library's last) then Duplicate, neither asking first. */
fun gradientCardMenu(count: Int, delete: () -> Unit, duplicate: () -> Unit): List<List<MenuItem>> = listOf(
    listOfNotNull(
        if (count > 1) MenuItem(tr("Delete"), PcIcons.MenuTrash, danger = true, act = delete) else null,
        MenuItem(tr("Duplicate"), PcIcons.MenuDuplicate, act = duplicate),
    ),
)

/** Which gradient stays chosen once gradient [gone] went, [chosen] having been: the next one takes a deleted chosen one's place. */
fun chosenAfterDelete(chosen: Int, gone: Int, count: Int): Int =
    (if (gone < chosen) chosen - 1 else chosen).coerceIn(0, (count - 2).coerceAtLeast(0))

/** Which gradient stays chosen once gradient [copied] was duplicated (the copy just after it), [chosen] having been. */
fun chosenAfterDuplicate(chosen: Int, copied: Int): Int = if (copied < chosen) chosen + 1 else chosen

/**
 * The library card's top with the keyboard [keyboard] tall up while its name is typed: risen to
 * stand 22.6 over the keyboard's top (its rest top [rest] when that is already higher).
 */
fun gradientCardTop(rest: Dp, screenHeight: Dp, keyboard: Dp): Dp =
    if (keyboard <= 0.dp) rest else minOf(rest, screenHeight - keyboard - AdjustSize.OverKeyboard - AdjustSize.LibraryHeight)

/**
 * How far the keyboard stands over the foot of the room the card is placed in: its inset [ime] (from
 * the window's foot, so over a bar of buttons too) less that bar ([foot]) the room already ends above.
 */
fun keysOverFoot(ime: Dp, foot: Dp): Dp = (ime - foot).coerceAtLeast(0.dp)

/** The stop's colours' arrow tip's x within the popover for a stop [stopX] from the popover's left: under it, kept clear of the popover's corners. */
fun popArrowX(stopX: Dp): Dp {
    val a = AdjustSize
    val least = a.PopCorner + a.ArrowWidth / 2
    return stopX.coerceIn(least, a.PopWidth - least)
}

/**
 * The stop's colours' left on the screen for a stop at screen x [stopX] on a [screenWidth]-wide
 * screen: centred over the stop, kept on the screen (so flush with its left for a stop near it, as
 * measured: the stop at 99.7, the popover at 0-260 with its arrow over the stop).
 */
fun stopPopoverX(stopX: Dp, screenWidth: Dp): Dp =
    (stopX - AdjustSize.PopWidth / 2).coerceIn(0.dp, (screenWidth - AdjustSize.PopWidth).coerceAtLeast(0.dp))

/**
 * While the field this modifies has focus, the window keeps still over the keyboard (it is not
 * panned), so the screen moves what must stay in sight by the keyboard's height itself (the
 * gradient card rising to stand over it); as it was again once the field lets go.
 */
@Composable
fun Modifier.keepWindowStill(): Modifier {
    val view = LocalView.current
    val before = remember { intArrayOf(NO_MODE) }
    fun window(): android.view.Window? {
        var ctx = view.context
        while (ctx is android.content.ContextWrapper) {
            if (ctx is android.app.Activity) return ctx.window
            ctx = ctx.baseContext
        }
        return null
    }
    DisposableEffect(view) { onDispose { if (before[0] != NO_MODE) window()?.setSoftInputMode(before[0]) } }
    return onFocusChanged { f ->
        val w = window() ?: return@onFocusChanged
        if (f.isFocused) {
            if (before[0] == NO_MODE) before[0] = w.attributes.softInputMode
            w.setSoftInputMode(stillSoftInput(w.attributes.softInputMode))
        } else if (before[0] != NO_MODE) {
            w.setSoftInputMode(before[0])
            before[0] = NO_MODE
        }
    }
}

private const val NO_MODE = Int.MIN_VALUE

/** [mode] with the keyboard's adjustment set to resize, its other parts kept: the window is not panned, the insets tell the keyboard's height. */
fun stillSoftInput(mode: Int): Int =
    (mode and android.view.WindowManager.LayoutParams.SOFT_INPUT_MASK_ADJUST.inv()) or android.view.WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE

/**
 * Gradient Map's library: its name, Add and Done, then the gradients in a strip, the chosen one
 * larger and in the middle; a tap maps by another, Add makes a new one first and maps by that,
 * a tap on the chosen one opens its editor in the same card.
 */
@Composable
private fun GradientLibrary(vm: PocketViewModel, session: CanvasSession, shown: AdjustShown, a: AdjustColors, screenHeight: Dp, read: () -> Unit, done: () -> Unit) {
    var made by remember { mutableIntStateOf(0) }
    var editing by remember { mutableStateOf(false) }
    val list = remember(made, vm.revision) { vm.gradients.list() }
    val chosen = shown.gradient.toInt().coerceIn(0, (list.size - 1).coerceAtLeast(0))
    val k = cardColors()
    val light = LocalPocketColors.current.light
    val glyph = if (light) k.ink else GradientDark.Glyph
    val extra = LocalWidthExtra.current
    val shape = SmoothCornerShape(CardSize.Corner)
    val top = screenHeight - AdjustSize.LibraryBottom - AdjustSize.LibraryHeight
    val density = LocalDensity.current
    val screenWidth = LocalConfiguration.current.screenWidthDp.dp
    // the name typed: the card rises over the keyboard, and back down after
    var typing by remember { mutableStateOf(false) }
    // the room ends over the bar of buttons, the keyboard's inset counts from under it
    val keyboard = keysOverFoot(with(density) { WindowInsets.ime.getBottom(density).toDp() }, footButtons())
    val shownTop by androidx.compose.animation.core.animateDpAsState(gradientCardTop(top, screenHeight, if (typing && editing) keyboard else 0.dp), label = "gradient card")
    // the gradient changed: the layer is mapped by it again
    fun remap() {
        session.adjustmentGradient(chosen.toUInt())
        made++
        read()
    }
    // the stop whose colours are open, and its middle's x on the screen
    var colouring by remember { mutableStateOf<Pair<Int, Dp>?>(null) }
    // Back in the editor goes back to the library, as its tick does (a stop's colours close first)
    InnerBack(editing, vm) {
        editing = false
        colouring = null
        made++
    }
    Box(
        Modifier.offset(AdjustSize.LibraryInset, shownTop).size(stretched(AdjustSize.LibraryWidth, extra), AdjustSize.LibraryHeight)
            .shadow(12.dp, shape).clip(shape).background(a.library)
            .border(if (light) AdjustSize.LibraryEdge else 1.dp, if (light) Color(0xFFD9D9D9) else GradientDark.Rim, shape)
            .pointerInput(Unit) { detectTapGestures { } },
    ) {
        Text(if (editing) tr("Gradient Map") else tr("Gradient Library"), Modifier.padding(start = AdjustSize.LibraryTitleX).paddingFromBaseline(top = AdjustSize.LibraryTitleBaseline), color = if (light) k.ink else GradientDark.Title, fontSize = 20.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1)
        Text(ADJUST_HINT, Modifier.padding(start = AdjustSize.LibraryTitleX).paddingFromBaseline(top = AdjustSize.LibrarySubtitleBaseline), color = LocalPocketColors.current.accent, fontSize = 14.sp, maxLines = 1)
        if (!editing) {
            Box(Modifier.offset(stretched(AdjustSize.LibraryAddX, extra), AdjustSize.LibraryButtonTop)) {
                Box(
                    Modifier.size(AdjustSize.LibraryButton).clip(CircleShape).background(a.libraryButton).clickable {
                        // made first in the row, mapped by and open in the editor at once (as measured)
                        val i = vm.gradients.addFirst()
                        session.adjustmentGradient(i)
                        made++
                        editing = true
                        read()
                    },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(PcIcons.Add, tr("Add"), Modifier.size(22.dp), tint = glyph)
                }
            }
        }
        // in the editor Done goes back to the library
        Box(Modifier.offset(stretched(AdjustSize.LibraryDoneX, extra), AdjustSize.LibraryButtonTop)) {
            DoneDisc(AdjustSize.LibraryButton, a.libraryButton, glyph) { if (editing) { editing = false; colouring = null; made++ } else done() }
        }
        val g = list.getOrNull(chosen)
        if (editing && g != null) {
            GradientEditor(vm, chosen, g, a, { remap() }, { typing = it }) { stop, x ->
                colouring = stop to x
                // its colour goes to History as the popover opens (as measured)
                g.stops.getOrNull(stop)?.let { vm.usedColour(it.rgb.toInt()) }
            }
        } else {
            val state = rememberLazyListState()
            LaunchedEffect(chosen, list.size) { if (list.isNotEmpty()) state.animateScrollToItem(chosen) }
            LazyRow(
                Modifier.offset(AdjustSize.StripX, AdjustSize.StripTop).size(stretched(AdjustSize.StripWidth, extra), AdjustSize.StripHeight).clip(SmoothCornerShape(16.dp)).background(a.strip),
                state = state,
                contentPadding = PaddingValues(horizontal = (stretched(AdjustSize.StripWidth, extra) - AdjustSize.Chosen.width.dp) / 2),
                horizontalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(AdjustSize.GradientGap),
                verticalAlignment = Alignment.Top,
            ) {
                itemsIndexed(list) { i, gi ->
                    val big = i == chosen
                    val s = if (big) AdjustSize.Chosen else AdjustSize.Other
                    Box(Modifier.width(s.width.dp).height(AdjustSize.GradientFoot)) {
                        GradientCard(gi, s, if (big) AdjustSize.GradientBand else AdjustSize.OtherBand, a, Modifier.align(Alignment.BottomStart), { card ->
                            // held: Delete then Duplicate over the card, neither asking first
                            val (mx, my) = gradientCardMenuOrigin((card.left + card.right) / 2, card.top, screenWidth)
                            vm.menu = MenuShown(
                                gradientCardMenu(
                                    list.size,
                                    delete = {
                                        val next = chosenAfterDelete(chosen, i, list.size)
                                        vm.gradients.delete(i.toUInt())
                                        // the next card takes a deleted chosen one's place; the canvas
                                        // keeps its map until another card is picked (as measured)
                                        if (i < chosen || chosen >= list.size - 1) session.adjustmentGradient(next.toUInt())
                                        made++
                                        read()
                                    },
                                    duplicate = {
                                        vm.gradients.duplicate(i.toUInt())
                                        if (i < chosen) session.adjustmentGradient(chosenAfterDuplicate(chosen, i).toUInt())
                                        made++
                                        read()
                                    },
                                ),
                                mx, my,
                            )
                        }) {
                            if (big) editing = true else { session.adjustmentGradient(i.toUInt()); read() }
                        }
                    }
                }
            }
        }
    }
    val open = colouring
    if (editing && open != null) {
        val (stop, stopX) = open
        val g = list.getOrNull(chosen)
        val rgb = g?.stops?.getOrNull(stop)?.rgb?.toInt()
        if (g == null || rgb == null) {
            colouring = null
        } else {
            StopColours(vm, rgb, (top - AdjustSize.PopAbove).coerceAtLeast(0.dp), stopX, {
                vm.gradients.setStopColour(chosen.toUInt(), stop.toUInt(), it.toUInt())
                remap()
            }) {
                vm.usedColour(vm.gradients.list().getOrNull(chosen)?.stops?.getOrNull(stop)?.rgb?.toInt() ?: rgb)
                colouring = null
            }
        }
    }
}

/**
 * The gradient editor in the library's card: the name (renamed as it's typed), the gradient as a
 * bar with its stops. A tap on a stop opens its colours ([onColour]), elsewhere on the bar adds a
 * stop there; a drag moves a stop; holding one offers to delete it (two are kept).
 */
@Composable
private fun GradientEditor(vm: PocketViewModel, index: Int, g: GradientInfo, a: AdjustColors, changed: () -> Unit, onTyping: (Boolean) -> Unit, onColour: (Int, Dp) -> Unit) {
    val c = LocalPocketColors.current
    val s = AdjustSize
    val width = stretched(s.EditorWidth, LocalWidthExtra.current)
    val density = LocalDensity.current
    val focus = androidx.compose.ui.platform.LocalFocusManager.current
    var name by remember(index) { mutableStateOf(androidx.compose.ui.text.input.TextFieldValue(g.name)) }
    val now by rememberUpdatedState(g)
    val changedNow by rememberUpdatedState(changed)
    val colour by rememberUpdatedState(onColour)
    val barAt = remember { AnchorBox() }
    val screenWidth = LocalConfiguration.current.screenWidthDp.dp
    // the stop a finger is on: drawn larger meanwhile
    var pressed by remember { mutableStateOf<Int?>(null) }
    Column(Modifier.offset(s.EditorX, s.EditorTop).width(width).clip(SmoothCornerShape(s.EditorCorner))) {
        Box(Modifier.fillMaxWidth().height(s.NameHeight).background(a.strip), contentAlignment = Alignment.CenterStart) {
          // a caret only, no drag handle under it (as the phone)
          CompositionLocalProvider(LocalTextSelectionColors provides TextSelectionColors(Color.Transparent, c.accent.copy(alpha = 0.4f))) {
            // a tap puts the caret at the name's end; "done" closes the keyboard, the name kept
            androidx.compose.foundation.text.BasicTextField(
                name,
                { t ->
                    name = t.copy(text = t.text.take(64))
                    if (name.text.isNotBlank()) vm.gradients.rename(index.toUInt(), name.text.trim())
                },
                Modifier.padding(start = s.NameX, end = s.NameX).fillMaxWidth().onFocusChanged { f ->
                    onTyping(f.isFocused)
                    if (f.isFocused) {
                        name = name.copy(selection = androidx.compose.ui.text.TextRange(name.text.length))
                    } else if (name.text.isBlank()) {
                        name = androidx.compose.ui.text.input.TextFieldValue(now.name)
                    }
                }.keepWindowStill(),
                textStyle = androidx.compose.ui.text.TextStyle(color = if (c.light) Color.Black else GradientDark.Name, fontSize = 15.sp), singleLine = true,
                keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(imeAction = androidx.compose.ui.text.input.ImeAction.Done),
                keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { focus.clearFocus() }),
                cursorBrush = androidx.compose.ui.graphics.SolidColor(c.accent),
            )
          }
        }
        Canvas(
            Modifier.fillMaxWidth().height(s.Bar).anchored(barAt, density).pointerInput(index) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    val g0 = now
                    val positions = g0.stops.map { it.position }
                    val hit = stopAt(down.position.x.toDp(), positions, width)
                    pressed = hit
                    val slop = viewConfiguration.touchSlop
                    var up = false
                    // still for the long-press time: a hold; lifted first: a tap; moved any way: a drag
                    val early = withTimeoutOrNull(viewConfiguration.longPressTimeoutMillis) {
                        while (true) {
                            val ev = awaitPointerEvent().changes.firstOrNull { it.id == down.id }
                            if (ev == null || !ev.pressed) { up = true; break }
                            if ((ev.position - down.position).getDistance() > slop) break
                        }
                    }
                    if (early == null) {
                        val bar = barAt.at
                        // with two stops a hold shows nothing; with more, any stop can go
                        if (hit != null && bar != null && stopDeletable(g0.stops.size)) {
                            val (mx, my) = stopMenuOrigin(bar.left + stopCentre(positions[hit], width), bar.top, screenWidth)
                            vm.menu = MenuShown(listOf(listOf(MenuItem(tr("Delete"), PcIcons.MenuTrash, danger = true) {
                                vm.gradients.deleteStop(index.toUInt(), hit.toUInt())
                                changedNow()
                            })), mx, my)
                        }
                        do { val e = awaitPointerEvent() } while (e.changes.any { it.pressed })
                    } else if (up) {
                        val bar = barAt.at
                        if (hit != null) colour(hit, (bar?.left ?: 0.dp) + stopCentre(positions[hit], width)) else {
                            vm.gradients.addStop(index.toUInt(), stopPosition(down.position.x.toDp(), width))
                            changedNow()
                        }
                    } else if (hit != null) {
                        // the stop follows the finger across 1:1 from where it was; up or down moves nothing
                        val from = stopCentre(positions[hit], width)
                        while (true) {
                            val ev = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                            if (!ev.pressed) break
                            vm.gradients.moveStop(index.toUInt(), hit.toUInt(), stopPosition(from + (ev.position.x - down.position.x).toDp(), width))
                            changedNow()
                            ev.consume()
                        }
                    }
                    pressed = null
                }
            },
        ) {
            // the gradient runs from the end stops' middles, flat in their colours beyond them
            drawRect(gradientBrush(g, s.StopEnd.toPx(), size.width - s.StopEnd.toPx()))
            for ((i, st) in g.stops.withIndex()) {
                val r = stopDiameter(i == pressed).toPx() / 2f
                val at = Offset(stopCentre(st.position, width).toPx(), size.height / 2f)
                drawCircle(Color(0xFF000000L or st.rgb.toLong()), r - s.StopRing.toPx() / 2f, at)
                drawCircle(stopRing(st.rgb.toInt()), r - s.StopRing.toPx() / 2f, at, style = Stroke(s.StopRing.toPx()))
            }
        }
    }
}

/** A stop's colours: the popover at the screen's left with the pickers, its arrow down to the stop at screen x [stopX]; a tap outside closes it. */
@Composable
private fun StopColours(vm: PocketViewModel, rgb: Int, top: Dp, stopX: Dp, onPick: (Int) -> Unit, onClose: () -> Unit) {
    // Back closes the popover first, as a tap beside it does, the gradient still being edited
    androidx.activity.compose.BackHandler { onClose() }
    val left = stopPopoverX(stopX, LocalConfiguration.current.screenWidthDp.dp)
    ColoursPopover(left, top, AdjustSize.PopHeight, popArrowX(stopX - left), ColourWheelSide.ABOVE, onClose) { tab, modifier ->
        OwnColourPickers(vm, rgb, tab, modifier, onPick)
    }
}

/**
 * The colours' popover [height] tall at [left], [top], with the pickers ([pickers], for the tab chosen) and their tabs
 * along its foot, its arrow [tip] from its left edge and pointing at what it is for: down with the popover above that
 * ([side]), up with it below. [atTitle] stands at the title's right. A tap outside closes it.
 */
@Composable
fun ColoursPopover(
    left: Dp, top: Dp, height: Dp, tip: Dp, side: ColourWheelSide, onClose: () -> Unit,
    atTitle: @Composable () -> Unit = {}, pickers: @Composable (ColourTab, Modifier) -> Unit,
) {
    val c = LocalPocketColors.current
    val s = AdjustSize
    var tab by remember { mutableStateOf(ColourTab.Disc) }
    Box(Modifier.fillMaxSize().pointerInput(Unit) { detectTapGestures { onClose() } })
    val shape = SmoothCornerShape(s.PopCorner)
    val fill = if (c.light) Color(0xFFECECEC) else GradientDark.Pop
    // the arrow: from the popover's edge out to a round tip at what it is for
    if (side != ColourWheelSide.OVER) {
        val above = side == ColourWheelSide.ABOVE
        val arrowTop = if (above) top + height - 1.dp else top - s.ArrowHeight
        Canvas(Modifier.offset(left, arrowTop).size(s.PopWidth, s.ArrowHeight + 1.dp)) {
            val at = tip.toPx()
            val half = s.ArrowWidth.toPx() / 2f
            val round = 2.5.dp.toPx()
            val y = { fromEdge: Float -> if (above) fromEdge else size.height - fromEdge }
            val h = size.height
            val p = Path().apply {
                moveTo(at - half, y(0f))
                lineTo(at - round, y(h - round))
                quadraticTo(at, y(h + round / 2f), at + round, y(h - round))
                lineTo(at + half, y(0f))
                close()
            }
            drawPath(p, fill)
        }
    }
    // the tabs along the foot, wherever that is
    val tabsTop = height - (s.PopHeight - s.PopTabsTop)
    Box(
        Modifier.offset(left, top).size(s.PopWidth, height).shadow(14.dp, shape).clip(shape).background(fill)
            .pointerInput(Unit) { detectTapGestures { } },
    ) {
        Text(tr("Colors"), Modifier.padding(start = s.PopTitleX).paddingFromBaseline(top = s.PopTitleBaseline), color = if (c.light) Color.Black else GradientDark.PopTitle, fontSize = 22.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1)
        Box(Modifier.align(Alignment.TopEnd).padding(top = 9.dp, end = 16.dp)) { atTitle() }
        pickers(tab, Modifier.offset(s.PopDiscX, s.PopDiscTop).size(s.PopDisc, (tabsTop - s.PopDiscTop - 4.dp).coerceAtLeast(0.dp)))
        // dark, the tabs stand on a bar of their own along the foot
        if (!c.light) Box(Modifier.offset(y = tabsTop).fillMaxWidth().height(height - tabsTop).background(GradientDark.PopTabs))
        Box(Modifier.offset(y = tabsTop)) {
            IconTabs(tab, s.PopTab, s.PopTab, s.PopTab, 46.dp, 42.dp, if (c.light) Color(0xFFC8C8C8) else GradientDark.PopTabChosen, if (c.light) Color(0xFF3B3B3B) else GradientDark.PopGlyph) { tab = it }
        }
    }
}

/** A gradient's card: its name, the gradient in a [band] along its foot. */
@Composable
private fun GradientCard(g: GradientInfo, s: Size, band: Dp, a: AdjustColors, modifier: Modifier, onHold: (Anchor) -> Unit, onTap: () -> Unit) {
    val density = LocalDensity.current
    val at = remember { AnchorBox() }
    val hold by rememberUpdatedState(onHold)
    val tap by rememberUpdatedState(onTap)
    Box(
        modifier.size(s.width.dp, s.height.dp).anchored(at, density).clip(SmoothCornerShape(12.dp)).background(a.gradientCard)
            .pointerInput(Unit) { detectTapGestures(onLongPress = { at.at?.let(hold) }) { tap() } },
    ) {
        Text(g.name, Modifier.align(Alignment.CenterStart).padding(start = AdjustSize.GradientNameX, bottom = band), color = a.gradientName, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
        Box(Modifier.align(Alignment.BottomStart).fillMaxWidth().height(band).background(gradientBrush(g)))
    }
}

/** A gradient as a brush from [startX] to [endX] (its left end to its right at first), flat in the end stops' colours beyond its outermost stops. */
fun gradientBrush(g: GradientInfo, startX: Float = 0f, endX: Float = Float.POSITIVE_INFINITY): Brush {
    val stops = gradientColourStops(g).map { it.first to Color(0xFF000000L or it.second.toLong()) }
    return when (stops.size) {
        0 -> Brush.horizontalGradient(listOf(Color.Black, Color.White), startX, endX)
        1 -> Brush.horizontalGradient(listOf(stops[0].second, stops[0].second), startX, endX)
        else -> Brush.horizontalGradient(*stops.toTypedArray(), startX = startX, endX = endX)
    }
}

/** A gradient's stops in order along it: where each stands (0..1) and its colour 0xRRGGBB. Before the first and after the last the colour runs flat (as measured: a stop left at 0.5 alone at the left end leaves its colour flat to the bar's end). */
fun gradientColourStops(g: GradientInfo): List<Pair<Float, Int>> =
    g.stops.sortedBy { it.position }.map { it.position.coerceIn(0f, 1f) to it.rgb.toInt() }

/**
 * The pucks on the canvas: Perspective Blur's (with its arrow, directional), Clone's source and
 * Chromatic Aberration's middle ([chroma], window pixels).
 */
@Composable
private fun Pucks(shown: AdjustShown, chroma: Offset?, cloneRing: androidx.compose.ui.graphics.ImageBitmap?) {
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
        if (clone != null) {
            // a clear ring, black or white pixel by pixel over what it is on (until that is read: black)
            val at = Offset(clone[0], clone[1])
            if (cloneRing != null) {
                drawImage(cloneRing, Offset(at.x - cloneRing.width / 2f, at.y - cloneRing.height / 2f))
            } else {
                val r = AdjustSize.ClonePuck.toPx() / 2f
                drawCircle(Color.Black.copy(alpha = CLONE_SOFT_ALPHA), r, at, style = Stroke(AdjustSize.CloneStroke.toPx() * 2.3f))
                drawCircle(Color.Black, r, at, style = Stroke(AdjustSize.CloneStroke.toPx()))
            }
        }
        if (chroma != null) puck(chroma)
    }
}
