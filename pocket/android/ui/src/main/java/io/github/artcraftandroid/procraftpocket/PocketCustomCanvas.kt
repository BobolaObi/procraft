package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.localized
import io.github.artcraftandroid.procraft.tr
import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.paddingFromBaseline
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.CanvasPreset
import io.github.artcraftandroid.procraft.ui.PcIcons
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/** The custom canvas editor as measured on a 390 × 844-pt phone (a 47-pt safe area at the top). */
object CustomSize {
    // the rail at the left: tabs 65 × 52 from 8 under the safe area, 62 apart
    val RailWidth = 81.dp
    val TabX = 8.dp
    val TabWidth = 65.dp
    val TabHeight = 52.dp
    val TabTop = 8.dp
    val TabPitch = 62.dp

    // the name: bold, its ink from x 111.7, its baseline 73.7 under the safe area
    val TitleX = 110.dp
    val TitleBaseline = 73.7.dp

    // the rows: 271 wide from x 99, 99 under the safe area; 47 tall, a point apart; labels 24 in, values ending 25 in
    val RowsX = 99.dp
    val RowsEnd = 20.dp
    val RowsTop = 99.dp
    val Row = 47.dp
    val Line = 1.dp
    val Corner = 20.dp
    val LabelX = 24.dp
    val ValueEnd = 25.dp

    /** The gaps between cards: Dimensions', Time-lapse settings', Canvas properties'. */
    val SizeGap = 25.dp
    val ChoiceGap = 27.dp
    val PropsGap = 16.dp

    /** Color profile: RGB | CMYK, a 34-tall capsule with 128 × 30 segments 11 apart, 2 inside it; the list 24 under it. */
    val KindHeight = 34.dp
    val KindPad = 2.dp
    val Kind = 128.dp
    val KindGap = 11.dp
    val ListGap = 24.dp

    /** The background colour's swatch. */
    val Swatch = 45.dp

    // the keypad: from 334 above the screen's bottom; keys 58 × 69, 61 and 72 apart, 7 under its top, centred
    val KeypadHeight = 334.dp
    val KeyWidth = 58.dp
    val KeyHeight = 69.dp
    val KeyPitchX = 61.dp
    val KeyPitchY = 72.dp
    val KeysTop = 7.dp
    val KeyCorner = 9.dp
}

/** Tab [i]'s top under a [safeTop] safe area. */
fun customTabTop(i: Int, safeTop: Dp): Dp = safeTop + CustomSize.TabTop + CustomSize.TabPitch * i

/** The tops of cards of [rows] rows each, [gap] apart, the first at [top]. */
fun customCardTops(rows: List<Int>, top: Dp, gap: Dp): List<Dp> {
    val out = ArrayList<Dp>()
    var y = top
    for (n in rows) {
        out += y
        y += CustomSize.Row * n + CustomSize.Line * (n - 1).coerceAtLeast(0) + gap
    }
    return out
}

/** The keypad's key at [column], [row]: its left edge on a [width]-wide screen and its top under the keypad's. */
fun customKeyAt(column: Int, row: Int, width: Dp): Pair<Dp, Dp> {
    val s = CustomSize
    val across = s.KeyPitchX * 4 + s.KeyWidth
    return (width - across) / 2 + s.KeyPitchX * column to s.KeysTop + s.KeyPitchY * row
}

/** The units sizes are typed in: the key's name, the unit's as a preset keeps it, and the mark after a size. */
enum class CustomUnit(val key: String, val unit: String, val mark: String) {
    MM("MM", "mm", "mm"), CM("CM", "cm", "cm"), IN("IN", "in", "″"), PX("PX", "px", "px")
}

/** The fields the keypad types into, in the order Next goes through them. */
enum class CustomField { Width, Height, Dpi }

/** The tabs of the rail, in order. */
val CUSTOM_TABS by localized { listOf(tr("Dimensions"), tr("Color profile"), tr("Time-lapse settings"), tr("Canvas properties")) }

/** The time-lapse's resolutions (with their sizes) and qualities, as the page lists them. */
val CUSTOM_RESOLUTIONS = listOf("1080p" to "1920 × 1080px", "2K" to "2732 × 2048px", "4K" to "3840 × 2160px")
val CUSTOM_QUALITIES by localized { listOf(tr("Low quality"), tr("Good quality"), tr("Studio quality"), tr("Lossless")) }

/**
 * A key pressed on the keypad, on what has been typed so far: a digit or the point added (one
 * point at most, and no more than seven characters), the last taken off; a field just entered
 * types from the start.
 */
fun customTyped(typed: String, key: String): String = when (key) {
    "⌫" -> typed.dropLast(1)
    "." -> if ('.' in typed || typed.length >= 7) typed else (typed.ifEmpty { "0" } + ".")
    else -> if (typed.length >= 7) typed else if (typed == "0") key else typed + key
}

/** The editor's colours: the light ones as measured, the dark ones the tablet's custom canvas'. */
data class CustomColors(
    val page: Color,
    val rail: Color,
    val card: Color,
    val choice: Color,
    val profileRow: Color,
    val kindTrack: Color,
    val title: Color,
    val ink: Color,
    val idle: Color,
    val typing: Color,
    val button: Color,
    val keypad: Color,
    val digit: Color,
    val key: Color,
    val unitChosen: Color,
    val swatchRing: Color,
)

val CustomLight = CustomColors(
    page = Color(0xFFF1F1F1), rail = Color(0xFFDEDEDE), card = Color(0xFFDEDEDE), choice = Color(0xFFD7D7D7), profileRow = Color(0xFFEAEAEA),
    kindTrack = Color(0xFFE4E4E4), title = Color(0xFF393939), ink = Color(0xFF3C3C3C), idle = Color(0xFF000000), typing = Color(0xFFB0B0B0),
    button = Color(0xFFFEFEFE), keypad = Color(0xFFD4D5DA), digit = Color(0xFFFEFEFE), key = Color(0xFFABB1BB), unitChosen = Color(0xFF818B96),
    swatchRing = Color(0xFFB4B4B4),
)

val CustomDark = CustomColors(
    page = Color(0xFF1F1F1F), rail = Color(0xFF282828), card = Color(0xFF282828), choice = Color(0xFF2E2E2E), profileRow = Color(0xFF2E2E2E),
    kindTrack = Color(0xFF333333), title = Color(0xFFAAAAAA), ink = Color(0xFFAAAAAA), idle = Color(0xFF797979), typing = Color(0xFF6E6E6E),
    button = Color(0xFF1A1A1A), keypad = Color(0xFF1A1A1A), digit = Color(0xFF525252), key = Color(0xFF2B2B2B), unitChosen = Color(0xFFA1A1A1),
    swatchRing = Color(0xFF5A5A5A),
)

/**
 * The kept presets as read, if they are a list: the core reads anything else as the standard
 * presets, which the new-canvas sheet lists already, so they would show twice.
 */
fun keptPresetList(saved: String?): String? = saved?.takeIf { it.trimStart().startsWith("[") && it.trimEnd().endsWith("]") }

/** Canvas presets made in the editor, and the last made, kept on the phone (the shared core reads and writes them). */
class PresetStore(context: Context) {
    private val prefs = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)

    /** The presets made in the editor; none before the first (the standard ones are listed apart). */
    fun presets(): List<CanvasPreset> {
        val saved = keptPresetList(prefs.getString(PRESETS, null)) ?: return emptyList()
        return runCatching { io.github.artcraftandroid.procraft.core.presetsFromJson(saved) }.getOrDefault(emptyList())
    }

    /** What the editor opens with: the last canvas made in it, or 2048 × 2048 px at 132 DPI. */
    fun start(): CanvasPreset = io.github.artcraftandroid.procraft.core.customCanvasStart(prefs.getString(LAST, null))

    fun keep(presets: List<CanvasPreset>, made: CanvasPreset) {
        prefs.edit()
            .putString(PRESETS, io.github.artcraftandroid.procraft.core.presetsJson(presets))
            .putString(LAST, io.github.artcraftandroid.procraft.core.customCanvasKept(made))
            .apply()
    }

    private companion object {
        const val FILE = "pocket_presets"
        const val PRESETS = "presets"
        const val LAST = "custom_last"
    }
}

/**
 * The custom canvas editor, full screen, from the new-canvas sheet's +: the rail of its four tabs
 * at the left; the canvas's name, Cancel (Import beside it on Color profile) and Done; the tab's
 * rows; and on Dimensions the keypad sizes are typed on, in millimetres, centimetres, inches or
 * pixels. Done keeps it as a preset and makes the canvas.
 */
@Composable
fun CustomCanvasPage(vm: PocketViewModel) {
    val c = LocalPocketColors.current
    val k = if (c.light) CustomLight else CustomDark
    val s = CustomSize
    val start = remember { vm.customCanvasStart() }
    var tab by remember { mutableIntStateOf(0) }
    var name by remember { mutableStateOf(start.name) }
    var width by remember { mutableFloatStateOf(start.sizeWidth) }
    var height by remember { mutableFloatStateOf(start.sizeHeight) }
    var dpi by remember { mutableFloatStateOf(start.dpi) }
    var unit by remember { mutableStateOf(CustomUnit.entries.firstOrNull { it.unit == start.unit } ?: CustomUnit.PX) }
    var field by remember { mutableStateOf<CustomField?>(CustomField.Width) }
    var typed by remember { mutableStateOf("") }
    var profile by remember { mutableStateOf(start.profile) }
    var cmyk by remember { mutableStateOf(io.github.artcraftandroid.procraft.core.isCmykProfile(start.profile)) }
    var resolution by remember { mutableIntStateOf(start.timeLapseResolution.toInt()) }
    var quality by remember { mutableIntStateOf(start.timeLapseQuality.toInt()) }
    var hevc by remember { mutableStateOf(start.timeLapseHevc) }
    var hidden by remember { mutableStateOf(start.backgroundHidden) }
    val background = start.background
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val importer = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            scope.launch {
                val bytes = withContext(Dispatchers.IO) { runCatching { context.contentResolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull() }
                bytes?.let { io.github.artcraftandroid.procraft.core.importProfile(it) }?.let { named ->
                    profile = named
                    cmyk = io.github.artcraftandroid.procraft.core.isCmykProfile(named)
                }
            }
        }
    }
    fun preset() = CanvasPreset(
        name.trim().ifEmpty { tr("Untitled Canvas") }, unit.unit, width, height, dpi, background, hidden,
        resolution.toUInt(), quality.toUInt(), hevc, profile,
    )
    // what has been typed goes into its field as it is left
    fun commit() {
        val v = typed.toFloatOrNull()
        if (v != null && v > 0f) when (field) {
            CustomField.Width -> width = v
            CustomField.Height -> height = v
            CustomField.Dpi -> dpi = v.coerceIn(1f, 9999f)
            null -> Unit
        }
        typed = ""
    }
    // the sizes kept in another unit: straight from one length to another, through the pixels otherwise
    fun convert(to: CustomUnit) {
        commit()
        val p = preset()
        val from = io.github.artcraftandroid.procraft.core.perInch(unit.unit)
        fun change(v: Float, px: Int) = io.github.artcraftandroid.procraft.core.perInch(to.unit)?.let { if (from != null) v / from * it else px / dpi * it } ?: px.toFloat()
        width = change(width, io.github.artcraftandroid.procraft.core.presetWidth(p).toInt())
        height = change(height, io.github.artcraftandroid.procraft.core.presetHeight(p).toInt())
        unit = to
    }
    fun focus(f: CustomField?) {
        commit()
        field = f
    }
    BackHandler { vm.closeCustomCanvas() }
    BoxWithConstraints(Modifier.fillMaxSize().background(k.page).pointerInput(Unit) { detectTapGestures { } }) {
        val safeTop = WindowInsets.safeDrawing.asPaddingValues().calculateTopPadding()
        // the rail and its tabs
        Box(Modifier.width(s.RailWidth).fillMaxHeight().background(k.rail))
        val glyphs = listOf(PcIcons.InfoDimensions to 50.dp, PcIcons.InfoProfile to 34.dp, PcIcons.InfoVideo to 56.dp, PcIcons.TabCanvas to 40.dp)
        glyphs.forEachIndexed { i, (glyph, side) ->
            val chosen = i == tab
            Box(
                Modifier.offset(s.TabX, customTabTop(i, safeTop)).size(s.TabWidth, s.TabHeight).clip(CircleShape)
                    .background(if (chosen) c.accent else Color.Transparent).clickable { focus(null); tab = i },
                contentAlignment = Alignment.Center,
            ) {
                Icon(glyph, CUSTOM_TABS[i], Modifier.requiredSize(side), tint = if (chosen) c.onAccent else k.idle)
            }
        }
        // the name; Import (Color profile's) and Cancel in a white capsule, and Done
        val (importX, cancelX, doneX) = infoButtonsX(maxWidth)
        val capsuleX = if (tab == 1) importX else cancelX
        BasicTextField(
            name, { name = it.take(64) }, singleLine = true,
            textStyle = TextStyle(color = k.title, fontSize = 20.sp, fontWeight = FontWeight.Bold),
            cursorBrush = SolidColor(c.accent),
            modifier = Modifier.offset(x = s.TitleX, y = safeTop).width((capsuleX - s.TitleX - 8.dp).coerceAtLeast(40.dp)).paddingFromBaseline(top = s.TitleBaseline),
        )
        Row(
            Modifier.offset(capsuleX, safeTop + InfoSize.CancelTop).height(InfoSize.CancelHeight).shadow(6.dp, CircleShape).clip(CircleShape).background(k.button),
            horizontalArrangement = Arrangement.spacedBy(cancelX - importX - InfoSize.CancelWidth), verticalAlignment = Alignment.CenterVertically,
        ) {
            if (tab == 1) {
                Box(Modifier.size(InfoSize.CancelWidth, InfoSize.CancelHeight).clickable { runCatching { importer.launch(arrayOf("*/*")) } }, contentAlignment = Alignment.Center) {
                    Icon(PcIcons.TabImport, tr("Import"), Modifier.size(24.dp), tint = if (c.light) Color.Black else k.ink)
                }
            }
            Box(Modifier.size(InfoSize.CancelWidth, InfoSize.CancelHeight).clickable { vm.closeCustomCanvas() }, contentAlignment = Alignment.Center) {
                Icon(PcIcons.Cross, tr("Cancel"), Modifier.size(30.dp), tint = if (c.light) Color.Black else k.ink)
            }
        }
        Box(Modifier.offset(doneX, safeTop)) {
            RoundButton(PcIcons.Tick, tr("Done"), size = InfoSize.DoneSize, fill = c.accent, tint = c.onAccent) {
                commit()
                vm.finishCustomCanvas(preset())
            }
        }
        // the tab's rows
        val rowsWidth = maxWidth - s.RowsX - s.RowsEnd
        val keypadShown = tab == 0 && field != null
        Column(
            Modifier.offset(s.RowsX, safeTop + s.RowsTop).width(rowsWidth).height(customRowsHeight(maxHeight, safeTop, footButtons(), keypadShown))
                .verticalScroll(rememberScrollState()),
        ) {
            when (tab) {
                0 -> {
                    Card(k) {
                        SizeRow(k, c.accent, tr("Width"), if (field == CustomField.Width && typed.isNotEmpty()) typed else io.github.artcraftandroid.procraft.core.presetNumber(width), unit.mark, field == CustomField.Width) { focus(CustomField.Width) }
                        RowLine(k)
                        SizeRow(k, c.accent, tr("Height"), if (field == CustomField.Height && typed.isNotEmpty()) typed else io.github.artcraftandroid.procraft.core.presetNumber(height), unit.mark, field == CustomField.Height) { focus(CustomField.Height) }
                    }
                    Box(Modifier.height(s.SizeGap))
                    Card(k) {
                        val p = preset()
                        SizeRow(k, c.accent, "DPI", if (field == CustomField.Dpi && typed.isNotEmpty()) typed else "${dpi.roundToInt()}", "", field == CustomField.Dpi) { focus(CustomField.Dpi) }
                        RowLine(k)
                        val layers = io.github.artcraftandroid.procraft.core.layersFor(
                            io.github.artcraftandroid.procraft.core.presetWidth(p).coerceAtLeast(1u), io.github.artcraftandroid.procraft.core.presetHeight(p).coerceAtLeast(1u),
                        )
                        SizeRow(k, c.accent, tr("Maximum Layers"), "$layers", "", false) {}
                    }
                }
                1 -> {
                    Box(Modifier.fillMaxWidth().height(s.KindHeight).clip(CircleShape).background(k.kindTrack)) {
                        listOf("RGB", "CMYK").forEachIndexed { i, label ->
                            val on = (i == 1) == cmyk
                            Box(
                                Modifier.offset(s.KindPad + (s.Kind + s.KindGap) * i, s.KindPad).size(s.Kind, s.KindHeight - s.KindPad * 2).clip(CircleShape)
                                    .background(if (on) c.accent else Color.Transparent).clickable { cmyk = i == 1 },
                                contentAlignment = Alignment.Center,
                            ) {
                                Text(label, color = if (on) c.onAccent else k.ink, fontSize = 15.sp, fontWeight = FontWeight.Medium, maxLines = 1)
                            }
                        }
                    }
                    Box(Modifier.height(s.ListGap))
                    val names = if (cmyk) io.github.artcraftandroid.procraft.core.cmykProfiles() else io.github.artcraftandroid.procraft.core.colorProfiles()
                    Card(k, k.page) {
                        names.forEachIndexed { i, n ->
                            if (i > 0) Box(Modifier.height(s.Line))
                            ChoiceRow(k, c.accent, c.onAccent, n, n == profile, fill = k.profileRow) { profile = n }
                        }
                    }
                }
                2 -> {
                    Card(k, k.page) {
                        CUSTOM_RESOLUTIONS.forEachIndexed { i, (label, size) ->
                            if (i > 0) Box(Modifier.height(s.Line))
                            ChoiceRow(k, c.accent, c.onAccent, label, i == resolution, detail = size) { resolution = i }
                        }
                    }
                    Box(Modifier.height(s.ChoiceGap))
                    Card(k, k.page) {
                        CUSTOM_QUALITIES.forEachIndexed { i, label ->
                            if (i > 0) Box(Modifier.height(s.Line))
                            ChoiceRow(k, c.accent, c.onAccent, label, i == quality, tick = true) { quality = i }
                        }
                    }
                    Box(Modifier.height(s.ChoiceGap))
                    Card(k, k.choice) {
                        SwitchRow(k, "HEVC", hevc, k.choice) { hevc = it }
                    }
                }
                else -> {
                    Card(k) {
                        Box(Modifier.fillMaxWidth().height(s.Row)) {
                            Text(tr("Background color"), Modifier.align(Alignment.CenterStart).padding(start = s.LabelX), color = k.ink, fontSize = 15.sp, maxLines = 1)
                            Box(
                                Modifier.align(Alignment.CenterEnd).padding(end = 12.dp).size(s.Swatch).clip(CircleShape)
                                    .background(rgbColour(background.toInt())).border(2.dp, k.swatchRing, CircleShape),
                            )
                        }
                    }
                    Box(Modifier.height(s.PropsGap))
                    Card(k) { SwitchRow(k, tr("Background hidden"), hidden) { hidden = it } }
                }
            }
        }
        if (keypadShown) {
            Keypad(k, c.light, maxWidth, unit, Modifier.align(Alignment.BottomStart).padding(bottom = footButtons()), onUnit = { convert(it) }, onKey = { typed = customTyped(typed, it) }, onNext = {
                val f = field ?: CustomField.Width
                focus(CustomField.entries[(f.ordinal + 1) % CustomField.entries.size])
            }, onDone = { focus(null) })
        }
    }
}

/** A card of rows, its rounded corners [Corner][CustomSize.Corner]; its lines between rows show [behind]. */
@Composable
private fun Card(k: CustomColors, behind: Color = k.page, content: @Composable () -> Unit) {
    Column(Modifier.fillMaxWidth().clip(SmoothCornerShape(CustomSize.Corner)).background(behind)) { content() }
}

@Composable
private fun RowLine(k: CustomColors) {
    Box(Modifier.fillMaxWidth().height(CustomSize.Line).background(k.page))
}

/** A size's row: its label, and its value (blue; grey while typed into) with its unit's mark. */
@Composable
private fun SizeRow(k: CustomColors, accent: Color, label: String, value: String, mark: String, typing: Boolean, onClick: () -> Unit) {
    Box(Modifier.fillMaxWidth().height(CustomSize.Row).background(k.card).clickable(onClick = onClick)) {
        Text(label, Modifier.align(Alignment.CenterStart).padding(start = CustomSize.LabelX), color = k.ink, fontSize = 15.sp, maxLines = 1)
        Row(Modifier.align(Alignment.CenterEnd).padding(end = CustomSize.ValueEnd), verticalAlignment = Alignment.CenterVertically) {
            Text(value, color = if (typing) k.typing else accent, fontSize = 15.sp, maxLines = 1)
            if (mark.isNotEmpty()) Text(" $mark", color = k.ink, fontSize = 15.sp, maxLines = 1)
        }
    }
}

/** A row of a list to pick one from: blue with white words while chosen, a tick at its right if [tick]. */
@Composable
private fun ChoiceRow(k: CustomColors, accent: Color, onAccent: Color, label: String, chosen: Boolean, detail: String? = null, tick: Boolean = false, fill: Color = k.choice, onClick: () -> Unit) {
    Box(Modifier.fillMaxWidth().height(CustomSize.Row).background(if (chosen) accent else fill).clickable(onClick = onClick)) {
        Text(label, Modifier.align(Alignment.CenterStart).padding(start = CustomSize.LabelX), color = if (chosen) onAccent else k.ink, fontSize = 15.sp, maxLines = 1)
        if (detail != null) Text(detail, Modifier.align(Alignment.CenterEnd).padding(end = CustomSize.ValueEnd), color = if (chosen) onAccent else k.ink, fontSize = 15.sp, maxLines = 1)
        if (tick && chosen) Icon(PcIcons.Tick, null, Modifier.align(Alignment.CenterEnd).padding(end = 16.dp).size(20.dp), tint = onAccent)
    }
}

@Composable
private fun SwitchRow(k: CustomColors, label: String, on: Boolean, fill: Color = k.card, onChange: (Boolean) -> Unit) {
    Box(Modifier.fillMaxWidth().height(CustomSize.Row).background(fill)) {
        Text(label, Modifier.align(Alignment.CenterStart).padding(start = CustomSize.LabelX), color = k.ink, fontSize = 15.sp, maxLines = 1)
        Box(Modifier.align(Alignment.CenterEnd).padding(end = 12.dp)) { PocketSwitch(on, onChange = onChange) }
    }
}

/** The keypad: the units down the left, the digits, and Backspace, Next and Done down the right. */
@Composable
private fun Keypad(
    k: CustomColors, light: Boolean, width: Dp, unit: CustomUnit, modifier: Modifier,
    onUnit: (CustomUnit) -> Unit, onKey: (String) -> Unit, onNext: () -> Unit, onDone: () -> Unit,
) {
    val s = CustomSize
    Box(modifier.fillMaxWidth().height(s.KeypadHeight).background(k.keypad).pointerInput(Unit) { detectTapGestures { } }) {
        fun at(column: Int, row: Int) = customKeyAt(column, row, width)
        CustomUnit.entries.forEachIndexed { row, u ->
            val (x, y) = at(0, row)
            Key(u.key, if (u == unit) k.unitChosen else k.key, if (u == unit && light) Color.White else k.ink, 15.sp, x, y, s.KeyWidth, s.KeyHeight) { onUnit(u) }
        }
        listOf(listOf("7", "8", "9"), listOf("4", "5", "6"), listOf("1", "2", "3")).forEachIndexed { row, keys ->
            keys.forEachIndexed { i, key ->
                val (x, y) = at(i + 1, row)
                Key(key, k.digit, k.ink, 24.sp, x, y, s.KeyWidth, s.KeyHeight) { onKey(key) }
            }
        }
        at(1, 3).let { (x, y) -> Key("0", k.digit, k.ink, 24.sp, x, y, s.KeyWidth + s.KeyPitchX, s.KeyHeight) { onKey("0") } }
        at(3, 3).let { (x, y) -> Key(".", k.digit, k.ink, 24.sp, x, y, s.KeyWidth, s.KeyHeight) { onKey(".") } }
        at(4, 0).let { (x, y) -> Key("⌫", k.key, k.ink, 20.sp, x, y, s.KeyWidth, s.KeyHeight) { onKey("⌫") } }
        at(4, 1).let { (x, y) -> Key(tr("Next"), k.key, k.ink, 15.sp, x, y, s.KeyWidth, s.KeyHeight) { onNext() } }
        at(4, 2).let { (x, y) -> Key(tr("Done"), k.key, k.ink, 15.sp, x, y, s.KeyWidth, s.KeyHeight + s.KeyPitchY) { onDone() } }
    }
}

@Composable
private fun Key(label: String, fill: Color, ink: Color, size: androidx.compose.ui.unit.TextUnit, x: Dp, y: Dp, width: Dp, height: Dp, onClick: () -> Unit) {
    Box(
        Modifier.offset(x, y).size(width, height).shadow(1.dp, SmoothCornerShape(CustomSize.KeyCorner)).clip(SmoothCornerShape(CustomSize.KeyCorner))
            .background(fill).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Text(label, color = ink, fontSize = size, maxLines = 1)
    }
}

/**
 * How tall the page's rows stand on a screen [maxHeight] tall: from under the title ([safeTop], the status bar's foot)
 * to the phone's buttons ([foot]), or to the keypad standing on them while a size is typed ([keypad]). The rows ran
 * under the buttons, a colour profile imported out of reach, and the keypad's foot lay under them.
 */
fun customRowsHeight(maxHeight: Dp, safeTop: Dp, foot: Dp, keypad: Boolean): Dp =
    (maxHeight - safeTop - CustomSize.RowsTop - foot - if (keypad) CustomSize.KeypadHeight else 0.dp).coerceAtLeast(0.dp)
