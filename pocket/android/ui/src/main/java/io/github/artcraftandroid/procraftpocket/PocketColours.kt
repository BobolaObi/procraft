package io.github.artcraftandroid.procraftpocket

import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.platform.LocalConfiguration
import io.github.artcraftandroid.procraft.core.PluginChoice
import io.github.artcraftandroid.procraft.message
import io.github.artcraftandroid.procraft.tr
import android.graphics.Bitmap
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.paddingFromBaseline
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.ColourModel
import io.github.artcraftandroid.procraft.core.colourModelDiscPick
import io.github.artcraftandroid.procraft.core.colourModelDiscPicture
import io.github.artcraftandroid.procraft.core.colourModelDiscPoint
import io.github.artcraftandroid.procraft.core.colourModelRgb
import io.github.artcraftandroid.procraft.core.colourModelRing
import io.github.artcraftandroid.procraft.core.colourModelRingHue
import io.github.artcraftandroid.procraft.core.colourModelRingTurn
import io.github.artcraftandroid.procraft.core.colourModelSquarePicture
import io.github.artcraftandroid.procraft.core.colourModelSquareSide
import io.github.artcraftandroid.procraft.ui.PcIcons
import io.github.artcraftandroid.procraft.ui.hsvToRgb
import io.github.artcraftandroid.procraft.ui.rgbToHsv
import java.nio.ByteBuffer
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.withContext
import kotlin.math.PI
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.roundToInt
import kotlin.math.sin
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import androidx.compose.ui.unit.IntOffset

/** Harmony's modes: each the turns (degrees) its other colours sit from the chosen one. */
enum class HarmonyMode(private val source: String, val degrees: List<Float>) {
    Complementary(message("Complementary"), listOf(180f)),
    SplitComplementary(message("Split Complementary"), listOf(150f, 210f)),
    Analogous(message("Analogous"), listOf(30f, -30f)),
    Triadic(message("Triadic"), listOf(120f, 240f)),
    Tetradic(message("Tetradic"), listOf(90f, 180f, 270f)),
    ;

    val label get() = tr(source)
}

/** The hues (0..1) Harmony shows for hue [h] in [mode]: the chosen one first, then the others. */
fun harmonyHues(h: Float, mode: HarmonyMode): List<Float> = listOf(h) + mode.degrees.map { ((h + it / 360f) % 1f + 1f) % 1f }

/** The colour panel's tabs, in order. */
enum class ColourTab(private val source: String, val sheetHeight: Dp, val expandedHeight: Dp) {
    // each tab's sheet stands as tall as measured (its grabber at 311, 292, 307, 324 and 392 of 844);
    // pulled up, the pickers' tabs show History over their tabs (grabber at 239, 220, 239, 252)
    Disc(message("Disc"), 533.dp, 605.dp),
    Classic(message("Classic"), 552.dp, 624.dp),
    Harmony(message("Harmony"), 537.dp, 605.dp),
    Value(message("Value"), 520.dp, 592.dp),
    Palettes(message("Palettes"), 452.dp, 452.dp),
    ;

    val label get() = tr(source)
}

/**
 * Colours › History, as measured (the sheet 8 in): "History" (13 semibold) 20.3 in, centred on
 * Clear (82.3 × 21.7, 15.3 in from the sheet's right, corners 6); 6 under it the row of ten slots,
 * 8 in, 358 × 35 (wider on a wider phone), corners 12, its foot 4 above the tabs.
 */
object HistorySize {
    val LabelX = 20.3.dp
    val ClearWidth = 82.3.dp
    val ClearHeight = 21.7.dp
    val ClearEnd = 15.3.dp
    val ClearCorner = 6.dp
    val ClearToRow = 6.dp
    val RowX = 8.dp
    val RowWidth = 358.dp
    val RowHeight = 35.dp
    val RowCorner = 12.dp
    val RowToTabs = 4.dp
    val Line = 0.5.dp
    /** A held slot lifts to 39.3 × 39, centred on it, corners 6. */
    val LiftWidth = 39.3.dp
    val LiftHeight = 39.dp
    val LiftCorner = 6.dp
}

/**
 * History on the dark interface, as measured (h1): the name light grey, Clear a dark grey with
 * grey words, the empty slots grey with hairlines of the sheet's near-black between them.
 */
object HistoryDark {
    val Label = Color(0xFFC4C4C4)
    /** Clear's fill: #2C2C2C-#303030 as read. */
    val Clear = Color(0xFF2E2E2E)
    val ClearText = Color(0xFFB4B4B4)
    /** The empty slots: #3A-#40, mostly #3B3B3B. */
    val Empty = Color(0xFF3B3B3B)
    /** The hairlines between empty slots: the sheet's colour (#252525; #2F2F2F at most where they blur). */
    val Line = Color(0xFF252525)
}

/** How many colours History shows. */
const val HISTORY_SLOTS = 10

/** History's ten slots, newest at the left: the colours kept, then empty ones (null). */
fun historySlots(colours: List<Int>): List<Int?> = List(HISTORY_SLOTS) { colours.getOrNull(it)?.and(0xFFFFFF) }

/** The slot a touch [x] from the row's left falls in, on a [width]-wide row. */
fun historySlotAt(x: Float, width: Float): Int = if (width <= 0f) 0 else (x / (width / HISTORY_SLOTS)).toInt().coerceIn(0, HISTORY_SLOTS - 1)

/** The disc's ring and gap as shares of its width (56.7 and 19.3 of the 361-pt disc; 54.6 and 18.3 of the onion sheet's 346.5). */
const val DISC_RING_SHARE = 56.7f / 361f
const val DISC_GAP_SHARE = 19.3f / 361f

/** The swatch a picker's touches set where the colour isn't the brush's (the onion skins', a gradient stop's): null, the brush's. */
val LocalSwatchPick = androidx.compose.runtime.staticCompositionLocalOf<((Int) -> Unit)?> { null }

/** 0xRRGGBB as a colour. */
fun rgbColour(rgb: Int): Color = Color(0xFF000000 or (rgb.toLong() and 0xFFFFFF))

/** A colour as 0xRRGGBB, from the core's three channels (0..1). */
fun rgbOf(c: List<Float>): Int = c.take(3).fold(0) { acc, v -> (acc shl 8) or (v.coerceIn(0f, 1f) * 255f + 0.5f).toInt() }

/** The brush colour for a kept one that can't be read: a saturated blue, as a first canvas has it. */
const val FIRST_BRUSH_RGB = 0x0077FF

/**
 * The brush colour (0xRRGGBB) a canvas opens on, from the hue, saturation and brightness the app
 * keeps it as (both interfaces' store); the first one for anything that isn't three numbers.
 */
fun openingRgb(kept: List<Float>): Int =
    if (kept.size == 3 && kept.all { it.isFinite() }) hsvToRgb(kept[0], kept[1], kept[2]) else FIRST_BRUSH_RGB

/**
 * What of the brush colour [now] (0xRRGGBB) the app's store keeps, the canvas given or last kept
 * with [given]: nothing while it is unchanged (a grey chosen in the full interface keeps the hue it
 * was chosen on), else its hue, saturation and brightness.
 */
fun brushColourToKeep(now: Int, given: Int): List<Float>? = if (now == given) null else rgbToHsv(now).toList()

/** Premultiplied RGBA bytes, [side] pixels square, as a picture. */
fun rgbaPicture(bytes: ByteArray, side: Int): ImageBitmap? {
    if (side <= 0 || bytes.size < side * side * 4) return null
    val b = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
    b.copyPixelsFromBuffer(ByteBuffer.wrap(bytes, 0, side * side * 4))
    return b.asImageBitmap()
}

/**
 * The colour panel, a sheet as tall as its tab needs: the title with the two swatches at the
 * right (the colour in use, then the secondary: a tap swaps them), the tab's picker, and the five
 * tabs along the bottom.
 */
@Composable
fun ColoursSheet(vm: PocketViewModel, session: CanvasSession) {
    val c = LocalPocketColors.current
    var tab by remember { mutableStateOf(ColourTab.Disc) }
    val rev = vm.revision
    val rgb = remember(rev) { rgbOf(session.color()) }
    // the colour as the panel opened, for a plugin's swatch of the colour before
    val opened = remember { rgbOf(session.color()) }
    val hsv = remember(rgb) { rgbToHsv(rgb) }
    // a grey keeps the hue it was given
    var keptHue by remember { mutableFloatStateOf(hsv[0]) }
    val hue = if (hsv[1] > 0f && hsv[2] > 0f) hsv[0] else keptHue
    fun pick(h: Float, s: Float, v: Float) {
        keptHue = h
        val out = colourModelRgb(ColourModel.HSB, h, s, v).toInt()
        session.setColor(((out shr 16) and 0xFF) / 255f, ((out shr 8) and 0xFF) / 255f, (out and 0xFF) / 255f)
        vm.changed()
    }
    // pulled up (kept while it is open, not the next time), the pickers show History over the tabs
    var expanded by remember { mutableStateOf(false) }
    val tall = expanded && tab != ColourTab.Palettes && !turned()
    // a palette's name tapped to rename it: the sheet at its full height until Return (as measured)
    val renaming = tab == ColourTab.Palettes && vm.palettes.renaming != null
    PocketSheet(
        palettesDetent(renaming, tall), { expanded = it == Detent.Half }, { vm.open(null) }, fill = c.coloursSheet,
        detents = if (renaming) listOf(Detent.Full) else if (tab == ColourTab.Palettes) listOf(Detent.Small) else listOf(Detent.Small, Detent.Half),
        height = if (renaming) null else if (tall) tab.expandedHeight else tab.sheetHeight, cardWidth = PocketSize.ColourCardWidth,
    ) {
        if (tab == ColourTab.Palettes) PalettesPage(vm, Modifier.weight(1f)) else ColourPickers(vm, session, tab, rgb, opened, hue, hsv, ::pick)
        if (tall) HistoryBlock(vm, tab.expandedHeight - tab.sheetHeight)
        ColourTabs(tab) { tab = it }
    }
}

/** The colour sheet's detent: full while a palette is renamed (its grabber 42 down, as measured), else as its tab stands. */
fun palettesDetent(renaming: Boolean, tall: Boolean): Detent = when {
    renaming -> Detent.Full
    tall -> Detent.Half
    else -> Detent.Small
}

/** How far the chosen colour tab's grey stands under its cell's top: centred, 4 (68 less 60, halved). */
fun colourTabFillTop(): Dp = (PocketSize.ColourTab - PocketSize.ColourTabFillHeight) / 2

/** The grey's top and foot over the sheet's foot (36 and 96 above it as measured: 740-800 over 836). */
fun colourTabFillSpan(): Pair<Dp, Dp> {
    val foot = PocketSize.ColourTabsFoot + colourTabFillTop()
    return foot + PocketSize.ColourTabFillHeight to foot
}

/** The Colors header (the colour in use and the secondary: a tap swaps them) over the tab's picker. */
@Composable
private fun ColumnScope.ColourPickers(vm: PocketViewModel, session: CanvasSession, tab: ColourTab, rgb: Int, opened: Int, hue: Float, hsv: FloatArray, pick: (Float, Float, Float) -> Unit) {
    val before = remember(vm.plugins.list) { colourBefore(vm.plugins.plugins) }
    val steps = remember(vm.plugins.list) { colourSteps(vm.plugins.plugins) }
    SheetHeader(tr("Colors"), titleX = PocketSize.SheetTitleX - PocketSize.SheetInset) {
        // a plugin's: the colour before (a tap goes back to it) beside the colour now
        if (before) {
            BeforeSwatch(rgbColour(opened), rgbColour(rgb)) {
                session.setColor(((opened shr 16) and 0xFF) / 255f, ((opened shr 8) and 0xFF) / 255f, (opened and 0xFF) / 255f)
                vm.changed()
            }
        } else {
            Swatch(rgbColour(rgb)) {}
        }
        Swatch(rgbColour(vm.secondary)) {
            val was = rgb
            val s = vm.secondary
            session.setColor(((s shr 16) and 0xFF) / 255f, ((s shr 8) and 0xFF) / 255f, (s and 0xFF) / 255f)
            vm.secondary = was
            session.setSecondaryColor(((was shr 16) and 0xFF) / 255f, ((was shr 8) and 0xFF) / 255f, (was and 0xFF) / 255f)
            vm.changed()
        }
    }
    // Value's cards stand 16 in from the screen's sides, the pickers 16 in from the sheet's
    Box(Modifier.weight(1f).fillMaxWidth().padding(horizontal = pickerSideInset(tab)), contentAlignment = Alignment.TopCenter) {
        when (tab) {
            ColourTab.Disc -> DiscPicker(hue, hsv[1], hsv[2], pick)
            ColourTab.Classic -> ClassicPicker(hue, hsv[1], hsv[2], remember(vm.plugins.list) { classicSquare(vm.plugins.plugins, session::pickerPicture) }, pick) {
                // plugins' menus at its corner
                ClassicMenuButton(vm, remember(vm.plugins.list) { classicMenuChoices(vm.plugins.plugins) })
            }
            ColourTab.Harmony -> HarmonyPicker(hue, hsv[1], hsv[2], pick)
            ColourTab.Value -> ValuePicker(rgb, hue, hsv[1], hsv[2], steps, pick)
            ColourTab.Palettes -> Unit
        }
    }
}

/** How far a picker stands in from the colour sheet's sides: Value's cards as the rows, the disc 6 (as measured), the others 16. */
fun pickerSideInset(tab: ColourTab): Dp = when (tab) {
    ColourTab.Value -> PocketSize.RowInset - PocketSize.SheetInset
    ColourTab.Disc -> PocketSize.DiscSideInset
    else -> 16.dp
}

@Composable
private fun Swatch(colour: Color, onTap: () -> Unit) {
    val c = LocalPocketColors.current
    val shape = SmoothCornerShape(PocketSize.SwatchCorner)
    Box(Modifier.size(PocketSize.SwatchWidth, PocketSize.SwatchHeight).clip(shape).background(colour).border(1.dp, c.glyphDim, shape).clickable(onClick = onTap))
}

/** The swatch a plugin splits: the colour before at the left (a tap there goes back to it), the colour now at the right. */
@Composable
private fun BeforeSwatch(before: Color, now: Color, onBefore: () -> Unit) {
    val c = LocalPocketColors.current
    val shape = SmoothCornerShape(PocketSize.SwatchCorner)
    Row(Modifier.size(PocketSize.SwatchWidth, PocketSize.SwatchHeight).clip(shape).border(1.dp, c.glyphDim, shape)) {
        Box(Modifier.weight(1f).fillMaxHeight().background(before).clickable(onClick = onBefore))
        Box(Modifier.weight(1f).fillMaxHeight().background(now))
    }
}

@Composable
private fun ColourTabs(tab: ColourTab, onTab: (ColourTab) -> Unit) {
    val c = LocalPocketColors.current
    val icons = listOf(PcIcons.ModeDisc, PcIcons.ModeClassic, PcIcons.ModeHarmony, PcIcons.ModeValue, PcIcons.ModePalettes)
    if (turned()) {
        // on a turned phone's card: the icons alone, 45 pt pitch
        Row(Modifier.padding(start = 10.dp, bottom = 12.dp)) {
            ColourTab.entries.forEachIndexed { i, t ->
                Box(
                    Modifier.size(PocketSize.ColourTabLandscapeWidth, PocketSize.ColourTabLandscapeHeight).clip(SmoothCornerShape(12.dp))
                        .background(if (t == tab) c.tabSelected else Color.Transparent).clickable { onTab(t) },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(icons[i], t.label, Modifier.size(30.dp), tint = if (t == tab) c.accent else c.glyph)
                }
            }
        }
        return
    }
    // spread across a wider phone, their margins kept
    val pitch = spread(PocketSize.ColourTabPitch, ColourTab.entries.size, LocalWidthExtra.current)
    // each a 68-pt cell 32 above the sheet's foot, the chosen one's grey 67 × 60 in its middle
    val fillTop = colourTabFillTop()
    Row(Modifier.padding(start = PocketSize.ColourTabsX - PocketSize.SheetInset, bottom = PocketSize.ColourTabsFoot), horizontalArrangement = Arrangement.spacedBy(pitch - PocketSize.ColourTab)) {
        ColourTab.entries.forEachIndexed { i, t ->
            Box(Modifier.size(PocketSize.ColourTab).clickable { onTab(t) }) {
                Box(
                    Modifier.align(Alignment.Center).size(PocketSize.ColourTabFillWidth, PocketSize.ColourTabFillHeight).clip(SmoothCornerShape(14.dp))
                        .background(if (t == tab) c.tabSelected else Color.Transparent),
                )
                Icon(icons[i], t.label, Modifier.align(Alignment.TopCenter).offset(y = fillTop + PocketSize.ColourTabGlyphCentre - 16.dp).size(32.dp), tint = if (t == tab) c.accent else c.glyph)
                Text(
                    t.label, Modifier.align(Alignment.TopCenter).paddingFromBaseline(top = fillTop + PocketSize.ColourTabLabelBaseline),
                    color = c.rowText, fontSize = PocketSize.ColourTabLabelSize.sp, maxLines = 1,
                )
            }
        }
    }
}

/** History: its name and Clear over the row of the last ten colours, in a block [height] tall over the tabs. */
@Composable
private fun HistoryBlock(vm: PocketViewModel, height: Dp) {
    val c = LocalPocketColors.current
    val s = HistorySize
    Box(Modifier.fillMaxWidth().height(height)) {
        Column(Modifier.align(Alignment.BottomStart).fillMaxWidth().padding(bottom = s.RowToTabs)) {
            Box(Modifier.fillMaxWidth().height(s.ClearHeight)) {
                Text(tr("History"), Modifier.align(Alignment.CenterStart).padding(start = s.LabelX), color = if (c.light) Color(0xFF222222) else HistoryDark.Label, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                Box(
                    Modifier.align(Alignment.CenterEnd).padding(end = s.ClearEnd).size(s.ClearWidth, s.ClearHeight).clip(SmoothCornerShape(s.ClearCorner))
                        .background(if (c.light) Color(0xFFEAEAEA) else HistoryDark.Clear).clickable { vm.clearHistory() },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(tr("Clear"), color = if (c.light) Color(0xFF2B2B2B) else HistoryDark.ClearText, fontSize = 12.sp, maxLines = 1)
                }
            }
            Box(Modifier.height(s.ClearToRow))
            HistoryRow(vm.history, if (c.light) Color(0xFFDDDDDD) else HistoryDark.Empty, if (c.light) c.coloursSheet else HistoryDark.Line) { vm.useColour(it) }
        }
    }
}

/**
 * The row: ten slots, filled ones touching, empty ones grey with a hairline of the sheet between;
 * a tap paints with a colour (the order stays), a hold lifts it until let go (nothing changes).
 */
@Composable
private fun HistoryRow(colours: List<Int>, empty: Color, sheet: Color, onTap: (Int) -> Unit) {
    val s = HistorySize
    val slots = historySlots(colours)
    val tap by rememberUpdatedState(onTap)
    var lifted by remember { mutableStateOf<Int?>(null) }
    val width = stretched(s.RowWidth, LocalWidthExtra.current)
    Box(Modifier.padding(start = s.RowX).size(width, s.RowHeight)) {
        Canvas(
            Modifier.matchParentSize().clip(SmoothCornerShape(s.RowCorner)).pointerInput(slots) {
                detectTapGestures(
                    onPress = { tryAwaitRelease(); lifted = null },
                    onLongPress = { p -> lifted = historySlotAt(p.x, size.width.toFloat()).takeIf { slots[it] != null } },
                    onTap = { p -> slots[historySlotAt(p.x, size.width.toFloat())]?.let(tap) },
                )
            },
        ) {
            val pitch = size.width / HISTORY_SLOTS
            drawRect(empty)
            slots.forEachIndexed { i, rgb -> if (rgb != null) drawRect(rgbColour(rgb), Offset(i * pitch, 0f), Size(pitch + 0.5f, size.height)) }
            val line = s.Line.toPx()
            for (i in 1 until HISTORY_SLOTS) if (slots[i - 1] == null && slots[i] == null) drawRect(sheet, Offset(i * pitch - line / 2f, 0f), Size(line, size.height))
        }
        lifted?.let { i ->
            val rgb = slots.getOrNull(i) ?: return@let
            val pitch = width / HISTORY_SLOTS
            val shape = SmoothCornerShape(s.LiftCorner)
            Box(
                Modifier.offset(pitch * i + (pitch - s.LiftWidth) / 2, (s.RowHeight - s.LiftHeight) / 2).size(s.LiftWidth, s.LiftHeight)
                    .shadow(8.dp, shape).clip(shape).background(rgbColour(rgb)),
            )
        }
    }
}

/**
 * The five pickers working on a colour of their own ([rgb], 0xRRGGBB), not the brush's: the onion
 * skins' and a gradient stop's. [onPick] hears each colour picked; Palettes' swatches pick too.
 */
@Composable
fun OwnColourPickers(vm: PocketViewModel, rgb: Int, tab: ColourTab, modifier: Modifier, onPick: (Int) -> Unit) {
    val hsv = remember(rgb) { rgbToHsv(rgb) }
    var keptHue by remember { mutableFloatStateOf(hsv[0]) }
    val hue = if (hsv[1] > 0f && hsv[2] > 0f) hsv[0] else keptHue
    val picked by rememberUpdatedState(onPick)
    val pick = { h: Float, s: Float, v: Float ->
        keptHue = h
        picked(colourModelRgb(ColourModel.HSB, h, s, v).toInt() and 0xFFFFFF)
    }
    HsbColourPickers(vm, rgb, hue, hsv[1], hsv[2], tab, modifier, pick, pickSwatch = { picked(it) })
}

/** The pickers of [tab] on the colour [rgb] standing at hue [h], saturation [s] and brightness [v] (0 to 1): each step tells [pick] where it stands, a palette's swatch [pickSwatch]. With [brightnessSlider], the disc has a brightness slider under it (a plugin's colour). */
@Composable
fun HsbColourPickers(
    vm: PocketViewModel, rgb: Int, h: Float, s: Float, v: Float, tab: ColourTab, modifier: Modifier,
    pick: (Float, Float, Float) -> Unit, pickSwatch: (Int) -> Unit, brightnessSlider: Boolean = false,
) {
    Box(modifier, contentAlignment = Alignment.TopCenter) {
        when (tab) {
            ColourTab.Disc -> if (brightnessSlider) {
                Column(horizontalAlignment = Alignment.CenterHorizontally) {
                    // the disc gives way where the popover is too short for both (a phone on its side)
                    Box(Modifier.weight(1f, fill = false)) { DiscPicker(h, s, v, pick) }
                    // from black to the colour at its brightest, its hue and saturation staying as they are
                    val stops = listOf(0x000000, colourModelRgb(ColourModel.HSB, h, s, 1f).toInt())
                    ColourLine(v, stops, PERCENT_STEP, false, Modifier.padding(top = BrightnessUnderDisc - ValueSize.LineTouch)) { pick(h, s, it) }
                }
            } else {
                DiscPicker(h, s, v, pick)
            }
            ColourTab.Classic -> ClassicPicker(h, s, v, remember(vm.plugins.list) { classicSquare(vm.plugins.plugins, { hue, n -> vm.session?.pickerPicture(hue, n) }) }, pick)
            ColourTab.Harmony -> HarmonyPicker(h, s, v, pick)
            ColourTab.Value -> ValuePicker(rgb, h, s, v, remember(vm.plugins.list) { colourSteps(vm.plugins.plugins) }, pick)
            ColourTab.Palettes -> androidx.compose.runtime.CompositionLocalProvider(LocalSwatchPick provides pickSwatch) { PalettesPage(vm, Modifier.fillMaxSize()) }
        }
    }
}

/**
 * The tabs as icons alone (the onion skins' sheet, a stop's popover): [cell]-wide boxes [pitch]
 * apart, the chosen one's icon blue on a [capsule]-sized rounded capsule of [fill].
 */
@Composable
fun IconTabs(tab: ColourTab, cell: Dp, cellHeight: Dp, pitch: Dp, capsule: Dp, capsuleHeight: Dp, fill: Color, glyph: Color, onTab: (ColourTab) -> Unit) {
    val c = LocalPocketColors.current
    val icons = listOf(PcIcons.ModeDisc, PcIcons.ModeClassic, PcIcons.ModeHarmony, PcIcons.ModeValue, PcIcons.ModePalettes)
    Box(Modifier.width(pitch * (ColourTab.entries.size - 1) + cell).height(cellHeight)) {
        ColourTab.entries.forEachIndexed { i, t ->
            Box(Modifier.offset(x = pitch * i).size(cell, cellHeight).clickable { onTab(t) }, contentAlignment = Alignment.Center) {
                if (t == tab) Box(Modifier.size(capsule, capsuleHeight).clip(SmoothCornerShape(14.dp)).background(fill))
                Icon(icons[i], t.label, Modifier.size(30.dp), tint = if (t == tab) c.accent else glyph)
            }
        }
    }
}

/** The room the brightness slider takes under a disc, the gap between them included. */
internal val BrightnessUnderDisc = 40.dp

/** The disc: the hue ring round the saturation and brightness disc, as the core draws and reads them. */
@Composable
private fun DiscPicker(h: Float, s: Float, v: Float, pick: (Float, Float, Float) -> Unit) {
    val now by rememberUpdatedState(Triple(h, s, v))
    val onPick by rememberUpdatedState(pick)
    val ringColours = remember { colourModelRing(ColourModel.HSB, 361u).map { rgbColour(it.toInt()) } }
    // as wide as the sheet, less where the sheet is too short for that (a wide phone)
    BoxWithConstraints(Modifier.aspectRatio(1f)) {
        val density = LocalDensity.current
        val outer = with(density) { maxWidth.toPx() } / 2f
        // the ring and gap keep their shares of the disc (the onion sheet's and a stop's are smaller)
        val ring = outer * 2f * DISC_RING_SHARE
        val inner = outer - ring - outer * 2f * DISC_GAP_SHARE
        val side = (inner * 2f).toInt().coerceAtLeast(1)
        val disc = remember(h, side) { rgbaPicture(colourModelDiscPicture(ColourModel.HSB, h, s, v, side.toUInt()), side) }
        val at = colourModelDiscPoint(ColourModel.HSB, h, s, v)
        Canvas(
            Modifier.matchParentSize().pointerInput(outer, inner) {
                fun touch(p: Offset) {
                    val (h0, s0, v0) = now
                    val dx = p.x - outer
                    val dy = p.y - outer
                    if (hypot(dx, dy) > inner + ring / 4f) {
                        val turn = ((atan2(-dy, dx) / (2f * PI.toFloat())) + 1f) % 1f
                        onPick(colourModelRingHue(ColourModel.HSB, turn), s0, v0)
                    } else {
                        val out = colourModelDiscPick(ColourModel.HSB, h0, s0, v0, dx / inner, dy / inner)
                        onPick(out[0], out[1], out[2])
                    }
                }
                detectTapGestures { touch(it) }
            }.pointerInput(outer, inner) {
                fun touch(p: Offset) {
                    val (h0, s0, v0) = now
                    val dx = p.x - outer
                    val dy = p.y - outer
                    if (hypot(dx, dy) > inner + ring / 4f) {
                        val turn = ((atan2(-dy, dx) / (2f * PI.toFloat())) + 1f) % 1f
                        onPick(colourModelRingHue(ColourModel.HSB, turn), s0, v0)
                    } else {
                        val out = colourModelDiscPick(ColourModel.HSB, h0, s0, v0, dx / inner, dy / inner)
                        onPick(out[0], out[1], out[2])
                    }
                }
                detectDragGestures { ch, _ -> touch(ch.position) }
            },
        ) {
            val centre = Offset(outer, outer)
            drawCircle(Brush.sweepGradient(ringColours.reversed(), centre), outer - ring / 2f, centre, style = Stroke(ring))
            disc?.let { drawImage(it, Offset(outer - side / 2f, outer - side / 2f)) }
            val turn = colourModelRingTurn(ColourModel.HSB, h) * 2f * PI.toFloat()
            val hueAt = centre + Offset(cos(turn), -sin(turn)) * (outer - ring / 2f)
            drawCircle(Color.White, ring / 2f - 2f, hueAt, style = Stroke(4f))
            val point = centre + Offset(at[0], at[1]) * inner
            drawCircle(Color.White, 18f, point, style = Stroke(4f))
        }
    }
}

/**
 * Classic: the saturation and brightness square over a hue slider; while a plugin has it ([plugin]: [classicSquare]), its
 * picture, touches and knob in the square's place, and while it has the hue on a ring of its own, no hue slider: the
 * hue's knob on its ring, a touch starting there moving the hue.
 */
@Composable
private fun ClassicPicker(h: Float, s: Float, v: Float, plugin: ClassicSquare?, pick: (Float, Float, Float) -> Unit, corner: @Composable BoxScope.() -> Unit = {}) {
    val hue by rememberUpdatedState(h)
    val saturation by rememberUpdatedState(s)
    val brightness by rememberUpdatedState(v)
    val onPick by rememberUpdatedState(pick)
    val square by rememberUpdatedState(plugin)
    val ringed = plugin?.huePoint?.invoke(h) != null
    // 340 across as measured, wider on a wider phone, less where the sheet is too short for that
    BoxWithConstraints { Column(Modifier.width(pickerSide(stretched(ClassicSide, LocalWidthExtra.current), maxWidth, maxHeight - if (ringed) 0.dp else ClassicUnder)), horizontalAlignment = Alignment.CenterHorizontally) {
        BoxWithConstraints(Modifier.fillMaxWidth().aspectRatio(1f).clip(SmoothCornerShape(8.dp))) {
            val px = with(LocalDensity.current) { maxWidth.roundToPx() }.coerceAtLeast(1)
            // the core draws the square at most so many pixels across: drawn stretched to the square
            val side = colourModelSquareSide(px.toUInt()).toInt()
            val own = remember(h, side, plugin == null) { if (plugin == null) rgbaPicture(colourModelSquarePicture(ColourModel.HSB, h, side.toUInt()), side) else null }
            // a plugin's, off the main thread: while a drag moves the hue faster than it is drawn, each drawn shows
            val drawn by produceState<ImageBitmap?>(null, plugin, px) {
                val p = plugin ?: return@produceState
                snapshotFlow { hue }.conflate().collect { at -> value = withContext(Dispatchers.Default) { p.picture(at, px)?.let { rgbaPicture(it, px) } } ?: value }
            }
            fun send(x: Float, y: Float, ring: Boolean) {
                classicTouch(square, x, y, ring, hue, saturation, brightness)?.let { (h2, s2, v2) -> onPick(h2, s2, v2) }
            }
            Canvas(
                Modifier.matchParentSize().pointerInput(Unit) {
                    var ring = false
                    detectDragGestures(onDragStart = { p -> ring = classicRing(square, p.x / size.width, p.y / size.height) }) { ch, _ ->
                        send(ch.position.x / size.width, ch.position.y / size.height, ring)
                    }
                }.pointerInput(Unit) {
                    detectTapGestures { p -> send(p.x / size.width, p.y / size.height, classicRing(square, p.x / size.width, p.y / size.height)) }
                },
            ) {
                (if (plugin == null) own else drawn)?.let { drawImage(it, dstSize = IntSize(size.width.roundToInt(), size.height.roundToInt()), filterQuality = FilterQuality.Low) }
                plugin?.huePoint?.invoke(h)?.takeIf { it.size >= 2 }?.let { drawCircle(Color.White, 14f, Offset(it[0] * size.width, it[1] * size.height), style = Stroke(4f)) }
                val (kx, ky) = classicKnob(plugin, s, v)
                drawCircle(Color.White, 14f, Offset(kx * size.width, ky * size.height), style = Stroke(4f))
            }
            corner()
        }
        if (!ringed) {
            Spacer(Modifier.height(16.dp))
            HueTrack(h) { pick(it, s, v) }
        }
    } }
}

/**
 * Plugins' menus at Classic's corner, while any has one ([choices]): three dots on a dark disc in the
 * square's lower left corner, opening the phone's menu of their choices, the ones that stand now in
 * the accent; picking one sets what it sets on its plugin, as its card would.
 */
@Composable
private fun BoxScope.ClassicMenuButton(vm: PocketViewModel, choices: List<PluginChoice>) {
    if (choices.isEmpty()) return
    val k = ClassicMenuSize
    val at = remember { AnchorBox() }
    val density = LocalDensity.current
    val screenHeight = LocalConfiguration.current.screenHeightDp.dp
    Box(
        Modifier.align(Alignment.BottomStart).padding(start = k.Inset - (k.Touch - k.Disc) / 2, bottom = k.Inset - (k.Touch - k.Disc) / 2).size(k.Touch)
            .anchored(at, density).clip(CircleShape).clickable {
                val a = at.at ?: return@clickable
                vm.menu = glassMenu(listOf(classicMenuItems(choices) { vm.plugins.choose(it) }), a, screenHeight)
            },
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier.size(k.Disc).clip(CircleShape).background(k.Fill).drawBehind {
                for (i in -1..1) drawCircle(Color.White, k.Dot.toPx(), center + Offset(i * k.DotPitch.toPx(), 0f))
            },
        )
    }
}

/** Classic's square as measured, and what stands under it (the gap and the hue slider). */
private val ClassicSide = 340.dp
private val ClassicUnder = 28.dp

/** Harmony's wheel as measured, and what stands round it (the mode, the gaps and the Brightness row). */
private val HarmonySide = 260.dp
private val HarmonyAround = 106.dp

/**
 * A colour picker's side: [wanted] (its measured side, wider on a wider phone), no more than the
 * [width] it stands in, nor the [height] the sheet leaves it.
 */
fun pickerSide(wanted: Dp, width: Dp, height: Dp): Dp = minOf(wanted, width, height).coerceAtLeast(0.dp)

@Composable
private fun HueTrack(h: Float, onHue: (Float) -> Unit) {
    val hue by rememberUpdatedState(onHue)
    val colours = remember { colourModelRing(ColourModel.HSB, 61u).map { rgbColour(it.toInt()) } }
    Canvas(
        Modifier.fillMaxWidth().height(12.dp).clip(CircleShape).pointerInput(Unit) {
            detectDragGestures { ch, _ -> hue((ch.position.x / size.width).coerceIn(0f, 1f)) }
        }.pointerInput(Unit) { detectTapGestures { p -> hue((p.x / size.width).coerceIn(0f, 1f)) } },
    ) {
        drawRect(Brush.horizontalGradient(colours))
        drawCircle(Color.White, size.height / 2f, Offset(h * size.width, size.height / 2f), style = Stroke(3f))
    }
}

/** Harmony: the hue round and saturation out on a wheel, the colour and its complement on it, brightness under it. */
@Composable
private fun HarmonyPicker(h: Float, s: Float, v: Float, pick: (Float, Float, Float) -> Unit) {
    val c = LocalPocketColors.current
    var mode by remember { mutableStateOf(HarmonyMode.Complementary) }
    var choosing by remember { mutableStateOf(false) }
    // Back: the modes' list closes, the sheet stays
    InnerBack(choosing) { choosing = false }
    val ringColours = remember { colourModelRing(ColourModel.HSB, 361u).map { rgbColour(it.toInt()) } }
    val brightness by rememberUpdatedState(v)
    val onPick by rememberUpdatedState(pick)
    val extra = LocalWidthExtra.current
    // the wheel 260 across as measured, wider on a wider phone, less where the sheet is too short
    BoxWithConstraints { val wheel = pickerSide(stretched(HarmonySide, extra), maxWidth, maxHeight - HarmonyAround); val room = maxWidth
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(mode.label, Modifier.clickable { choosing = !choosing }, color = c.accent, fontSize = 15.sp)
        if (choosing) {
            // the modes, the chosen one ticked; a tap picks and closes
            Column(Modifier.padding(top = 6.dp).width(240.dp).clip(SmoothCornerShape(12.dp)).background(c.row)) {
                for (m in HarmonyMode.entries) {
                    Row(
                        Modifier.fillMaxWidth().height(40.dp).clickable { mode = m; choosing = false }.padding(horizontal = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(m.label, Modifier.weight(1f), color = if (m == mode) c.accent else c.rowText, fontSize = 15.sp)
                        if (m == mode) Icon(PcIcons.Tick, null, Modifier.size(18.dp), tint = c.accent)
                    }
                }
            }
        } else {
            Spacer(Modifier.height(8.dp))
            Canvas(
                Modifier.size(wheel).pointerInput(Unit) {
                    detectDragGestures { ch, _ ->
                        val r = size.width / 2f
                        val dx = ch.position.x - r
                        val dy = ch.position.y - r
                        val turn = ((atan2(-dy, dx) / (2f * PI.toFloat())) + 1f) % 1f
                        onPick(colourModelRingHue(ColourModel.HSB, turn), (hypot(dx, dy) / r).coerceIn(0f, 1f), brightness)
                    }
                },
            ) {
                val r = size.width / 2f
                drawCircle(Brush.sweepGradient(ringColours.reversed(), center), r)
                drawCircle(Brush.radialGradient(listOf(Color.White, Color.White.copy(alpha = 0f)), center, r), r)
                drawCircle(Color.Black.copy(alpha = 1f - v), r)
                for (t in harmonyHues(h, mode)) {
                    val turn = colourModelRingTurn(ColourModel.HSB, t) * 2f * PI.toFloat()
                    drawCircle(Color.White, 16f, center + Offset(cos(turn), -sin(turn)) * (s * r), style = Stroke(4f))
                }
            }
            Spacer(Modifier.height(16.dp))
            SliderRow(tr("Brightness"), v, "${(v * 100).toInt()}%", stretched(340.dp, extra).coerceAtMost(room)) { pick(h, s, it) }
        }
    } }
}

/** Value's sizes, as measured (pt): cards 16 in from the screen's sides, each line's name, track and value on one line. */
object ValueSize {
    val CardHeight = 134.4.dp
    val CardGap = 16.7.dp
    val FirstLine = 18.3.dp
    val LinePitch = 48.9.dp
    val LineTouch = 36.dp
    val NameX = 13.3.dp
    val TrackX = 30.4.dp
    val TrackEnd = 60.4.dp
    val Track = 3.5.dp
    val ThumbWidth = 15.5.dp
    val ThumbHeight = 8.9.dp
    val ValueEnd = 13.dp
    val HexHeight = 32.2.dp
    val PillWidth = 77.dp
    val PillHeight = 16.7.dp
    val PillEnd = 7.8.dp
}

/** What a Value line's track runs through, from its left end to its right (0xRRGGBB). */
enum class ValueLine { Saturation, Brightness, Red, Green, Blue }

/**
 * The colours a Value line's track runs through for the colour [rgb] at hue [h], saturation [s] and
 * brightness [v], as measured: saturation from a mid grey to the colour at full saturation,
 * brightness from black to white, red, green and blue each from none of it to all, the other two
 * kept. (The hue line runs round the hues, as the ring.)
 */
fun valueTrack(line: ValueLine, rgb: Int, full: Int): List<Int> {
    val r = (rgb shr 16) and 0xFF
    val g = (rgb shr 8) and 0xFF
    val b = rgb and 0xFF
    return when (line) {
        ValueLine.Saturation -> listOf(0x808080, full)
        ValueLine.Brightness -> listOf(0x000000, 0xFFFFFF)
        ValueLine.Red -> listOf((g shl 8) or b, 0xFF0000 or (g shl 8) or b)
        ValueLine.Green -> listOf((r shl 16) or b, (r shl 16) or 0x00FF00 or b)
        ValueLine.Blue -> listOf((r shl 16) or (g shl 8), (r shl 16) or (g shl 8) or 0xFF)
    }
}

/** The colour a track running evenly through [stops] shows at [t] (0..1): what its thumb is filled with. */
fun trackColourAt(stops: List<Int>, t: Float): Int {
    if (stops.isEmpty()) return 0
    if (stops.size == 1) return stops[0]
    val at = t.coerceIn(0f, 1f) * (stops.size - 1)
    val i = at.toInt().coerceAtMost(stops.size - 2)
    val f = at - i
    fun mix(shift: Int): Int {
        val a = (stops[i] shr shift) and 0xFF
        val z = (stops[i + 1] shr shift) and 0xFF
        return (a + (z - a) * f + 0.5f).toInt().coerceIn(0, 255)
    }
    return (mix(16) shl 16) or (mix(8) shl 8) or mix(0)
}

/** Value: hue, saturation and brightness, then red, green and blue, each a line of its own; the hexadecimal under them. */
@Composable
private fun ValuePicker(rgb: Int, h: Float, s: Float, v: Float, steps: Boolean, pick: (Float, Float, Float) -> Unit) {
    val c = LocalPocketColors.current
    var typing by remember { mutableStateOf<String?>(null) }
    // Back: the keypad closes untyped, as a second tap on Hexadecimal does; the sheet stays
    InnerBack(typing != null) { typing = null }
    fun fromRgb(r: Int, g: Int, b: Int) {
        val hsv = rgbToHsv((r shl 16) or (g shl 8) or b)
        pick(if (hsv[1] > 0f) hsv[0] else h, hsv[1], hsv[2])
    }
    val r = (rgb shr 16) and 0xFF
    val g = (rgb shr 8) and 0xFF
    val b = rgb and 0xFF
    val hues = remember { colourModelRing(ColourModel.HSB, 61u).map { it.toInt() } }
    val full = colourModelRgb(ColourModel.HSB, h, 1f, v).toInt()
    Box {
        Column(Modifier.verticalScroll(rememberScrollState())) {
            ValueCard {
                // rounded, so a step a plugin has a tap take always shows
                ValueLineRow(0, "H", h, "${(h * 360).roundToInt()}°", hues, HUE_STEP, steps) { pick(it, s, v) }
                ValueLineRow(1, "S", s, "${(s * 100).roundToInt()}%", valueTrack(ValueLine.Saturation, rgb, full), PERCENT_STEP, steps) { pick(h, it, v) }
                ValueLineRow(2, "B", v, "${(v * 100).roundToInt()}%", valueTrack(ValueLine.Brightness, rgb, full), PERCENT_STEP, steps) { pick(h, s, it) }
            }
            Spacer(Modifier.height(ValueSize.CardGap))
            ValueCard {
                ValueLineRow(0, "R", r / 255f, "$r", valueTrack(ValueLine.Red, rgb, full), LEVEL_STEP, steps) { fromRgb((it * 255f).roundToInt(), g, b) }
                ValueLineRow(1, "G", g / 255f, "$g", valueTrack(ValueLine.Green, rgb, full), LEVEL_STEP, steps) { fromRgb(r, (it * 255f).roundToInt(), b) }
                ValueLineRow(2, "B", b / 255f, "$b", valueTrack(ValueLine.Blue, rgb, full), LEVEL_STEP, steps) { fromRgb(r, g, (it * 255f).roundToInt()) }
            }
            Spacer(Modifier.height(ValueSize.CardGap))
            Box(
                Modifier.fillMaxWidth().height(ValueSize.HexHeight).clip(SmoothCornerShape(12.dp)).background(c.row)
                    .clickable { typing = if (typing == null) "" else null },
            ) {
                Text(tr("Hexadecimal"), Modifier.align(Alignment.CenterStart).padding(start = ValueSize.NameX), color = c.rowText, fontSize = 15.sp, maxLines = 1)
                Box(
                    Modifier.align(Alignment.CenterEnd).padding(end = ValueSize.PillEnd).size(ValueSize.PillWidth, ValueSize.PillHeight)
                        .clip(SmoothCornerShape(5.dp)).background(c.pill),
                    contentAlignment = Alignment.Center,
                ) {
                    Text("#" + (typing?.padEnd(6, '·') ?: "%06X".format(rgb)), color = c.rowText, fontSize = 12.sp, maxLines = 1)
                }
            }
        }
        // the keypad floats over the page at its measured place, in a window of its own so it stands
        // over the tabs and takes touches there too
        typing?.let { typed ->
            val density = LocalDensity.current
            val at = with(density) { IntOffset(HexKeypadSize.X.roundToPx(), HexKeypadSize.Y.roundToPx()) }
            Popup(offset = at, properties = PopupProperties(focusable = false, clippingEnabled = false)) {
                HexKeypad { key ->
                    val next = if (key == null) typed.dropLast(1) else (typed + key).take(6)
                    typing = next
                    if (next.length == 6) {
                        val v6 = next.toInt(16)
                        fromRgb((v6 shr 16) and 0xFF, (v6 shr 8) and 0xFF, v6 and 0xFF)
                        typing = null
                    }
                }
            }
        }
    }
}

/**
 * The hexadecimal keypad's panel, as measured: 257 × 339, its left 8 in from the Value cards' (24
 * on the phone) and its top 71 under the first card's (462 under 391); the keys 77 × 50, 4 apart,
 * from 9 in and 10 down; corners 22.
 */
object HexKeypadSize {
    val X = 8.dp
    val Y = 71.dp
    val Width = 257.dp
    val Height = 339.dp
    val KeysX = 9.dp
    val KeysY = 10.dp
    val Corner = 22.dp
    /** The light panel: #F3F1F4-#F4F4F6 as read. */
    val LightFill = Color(0xFFF4F3F5)
}

/** A Value card: three lines, 48.9 apart, on a rounded card across the sheet. */
@Composable
private fun ValueCard(lines: @Composable () -> Unit) {
    val c = LocalPocketColors.current
    Box(Modifier.fillMaxWidth().height(ValueSize.CardHeight).clip(SmoothCornerShape(12.dp)).background(c.row)) { lines() }
}

/** A unit a Value line steps by while a plugin has a tap at either end step: a degree of hue, a percent, a level of red, green or blue. */
const val HUE_STEP = 1f / 360f
const val PERCENT_STEP = 0.01f
const val LEVEL_STEP = 1f / 255f

/** How far in from either end of a Value line's track a tap steps it, while a plugin has it step (as the Full interface has it). */
val ValueStepEnd = 18.dp

/**
 * What a tap at [x] along a Value track [width] wide sets its value (now [value]) to: where it lands;
 * while a plugin has the lines step ([steps]), a tap within [end] of either end steps it one [unit]
 * that way instead, from the unit it is nearest, kept within 0..1.
 */
fun valueTap(x: Float, width: Float, value: Float, steps: Boolean, end: Float, unit: Float): Float {
    val at = if (width > 0f) (x / width).coerceIn(0f, 1f) else 0f
    if (!steps || unit <= 0f) return at
    val side = when {
        x < end -> -1
        x > width - end -> 1
        else -> return at
    }
    return ((Math.round(value / unit) + side) * unit).coerceIn(0f, 1f)
}

/**
 * The [index]th line of a Value card: its [name] at the left, a track running through [stops] with
 * a capsule thumb at [value] (filled with the track's colour there), and [text] at the right. A tap
 * or a slide along the track sets the value; while a plugin has it step ([steps]), a tap at either
 * end steps it one [unit] ([valueTap]).
 */
@Composable
private fun ValueLineRow(index: Int, name: String, value: Float, text: String, stops: List<Int>, unit: Float, steps: Boolean, onChange: (Float) -> Unit) {
    val c = LocalPocketColors.current
    val s = ValueSize
    Box(Modifier.offset(y = s.FirstLine + s.LinePitch * index - s.LineTouch / 2).fillMaxWidth().height(s.LineTouch)) {
        Text(name, Modifier.align(Alignment.CenterStart).padding(start = s.NameX), color = c.rowText, fontSize = 14.sp, maxLines = 1)
        Text(text, Modifier.align(Alignment.CenterEnd).padding(end = s.ValueEnd), color = c.rowText, fontSize = 14.sp, maxLines = 1)
        ColourLine(value, stops, unit, steps, Modifier.padding(start = s.TrackX, end = s.TrackEnd), onChange)
    }
}

/** A slider's track running evenly through [stops] (0xRRGGBB) and its thumb at [value] (0..1), filled with the colour under it; a tap or a slide sets the value, with [steps] a tap at either end one [unit]. */
@Composable
private fun ColourLine(value: Float, stops: List<Int>, unit: Float, steps: Boolean, modifier: Modifier, onChange: (Float) -> Unit) {
    val change by rememberUpdatedState(onChange)
    val now by rememberUpdatedState(value)
    val stepping by rememberUpdatedState(steps)
    val s = ValueSize
    Canvas(
        modifier.fillMaxWidth().height(s.LineTouch).pointerInput(Unit) {
            detectTapGestures { p -> change(valueTap(p.x, size.width.toFloat(), now, stepping, ValueStepEnd.toPx(), unit)) }
        }.pointerInput(Unit) {
            detectDragGestures { ch, _ -> change((ch.position.x / size.width).coerceIn(0f, 1f)) }
        },
    ) {
        val y = size.height / 2f
        val track = s.Track.toPx()
        drawRoundRect(
            Brush.horizontalGradient(stops.map { rgbColour(it) }), Offset(0f, y - track / 2f), Size(size.width, track), CornerRadius(track / 2f),
        )
        val tw = s.ThumbWidth.toPx()
        val th = s.ThumbHeight.toPx()
        val x = (size.width - tw) * value.coerceIn(0f, 1f)
        drawRoundRect(rgbColour(trackColourAt(stops, value)), Offset(x, y - th / 2f), Size(tw, th), CornerRadius(th / 2f))
    }
}

/**
 * The hexadecimal keypad on the dark interface, as measured (cv2, cv3): a glass between the keys,
 * #2D2F30 at the top darkening to #222222 lower down; the keys, which let it through, darkening
 * with it from the top row to the bottom (0xRRGGBB); the digits near white, Backspace's glyph grey.
 */
object HexKeypadDark {
    val GlassTop = Color(0xFF2D2F30)
    val GlassBottom = Color(0xFF222222)
    /** The upper rows' keys: #494948-#4A4A49 as read. */
    const val KeyTop = 0x4A4A49
    /** The lowest rows' keys: #3F3F40-#444445 as read. */
    const val KeyBottom = 0x424243
    val Digit = Color(0xFFEDEDED)
    val Backspace = Color(0xFFA8A8A8)
}

/** The hexadecimal keypad's rows: D E F, A B C, three rows of digits, then 0 and Backspace. */
const val HEX_KEY_ROWS = 6

/** A key's fill in the dark keypad's [row] (0 the top): from [HexKeypadDark.KeyTop] evenly down to [HexKeypadDark.KeyBottom]. */
fun hexKeyDark(row: Int): Color =
    rgbColour(trackColourAt(listOf(HexKeypadDark.KeyTop, HexKeypadDark.KeyBottom), row.coerceIn(0, HEX_KEY_ROWS - 1) / (HEX_KEY_ROWS - 1f)))

/** The hexadecimal keypad: D E F, A B C, then the digits, 0 twice as wide beside Backspace (null). */
@Composable
private fun HexKeypad(onKey: (Char?) -> Unit) {
    val c = LocalPocketColors.current
    val rows = listOf("DEF", "ABC", "789", "456", "123")
    // the panel's glass shows between the keys (the dark one darkening downwards)
    val k = HexKeypadSize
    val shape = SmoothCornerShape(k.Corner)
    val glass = if (c.light) Modifier.background(k.LightFill) else Modifier.background(Brush.verticalGradient(listOf(HexKeypadDark.GlassTop, HexKeypadDark.GlassBottom)))
    Column(
        Modifier.size(k.Width, k.Height).shadow(14.dp, shape).clip(shape).then(glass).padding(start = k.KeysX, top = k.KeysY),
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        rows.forEachIndexed { r, row ->
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                for (k in row) Key(k.toString(), 77.dp, r) { onKey(k) }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
            Key("0", 158.dp, rows.size) { onKey('0') }
            Box(
                Modifier.size(77.dp, 50.dp).clip(SmoothCornerShape(10.dp)).background(if (c.light) c.row else hexKeyDark(rows.size)).clickable { onKey(null) },
                contentAlignment = Alignment.Center,
            ) {
                Icon(PcIcons.HexBackspace, tr("Backspace"), Modifier.size(28.dp), tint = if (c.light) c.glyph else HexKeypadDark.Backspace)
            }
        }
    }
}

/** A key of the hexadecimal keypad, in its [row] (0 the top). */
@Composable
private fun Key(label: String, width: Dp, row: Int, onTap: () -> Unit) {
    val c = LocalPocketColors.current
    Box(Modifier.size(width, 50.dp).clip(SmoothCornerShape(10.dp)).background(if (c.light) c.row else hexKeyDark(row)).clickable(onClick = onTap), contentAlignment = Alignment.Center) {
        Text(label, color = if (c.light) c.title else HexKeypadDark.Digit, fontSize = 22.sp, fontWeight = FontWeight.Medium)
    }
}
