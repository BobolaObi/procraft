package io.github.artcraftandroid.procraftpocket

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.paddingFromBaseline
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.BrushLibraryInfo
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.SourceKind
import io.github.artcraftandroid.procraft.core.ThumbnailImage
import io.github.artcraftandroid.procraft.ui.PcIcons
import java.nio.ByteBuffer
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** A picture the core drew (RGBA, its alpha premultiplied) as Compose shows one. */
fun ThumbnailImage.toImageBitmap(): ImageBitmap? {
    if (width == 0u || height == 0u) return null
    val b = Bitmap.createBitmap(width.toInt(), height.toInt(), Bitmap.Config.ARGB_8888)
    b.copyPixelsFromBuffer(ByteBuffer.wrap(rgba))
    return b.asImageBitmap()
}

/**
 * The brush library, a sheet: half up, the libraries side by side as cards (the one in use edged
 * blue); full, one library's sets down the left and the chosen set's brushes beside them. A tap on
 * a brush picks it; on the picked one, the brush studio opens.
 */
@Composable
fun BrushLibrarySheet(vm: PocketViewModel, session: CanvasSession) {
    var detent by remember { mutableStateOf(Detent.Half) }
    val rev = vm.revision
    PocketSheet(detent, { detent = it }, { vm.open(null) }) {
        if (detent == Detent.Half) {
            val libraries = remember(rev) { session.brushLibraries() }
            SheetHeader("Brush Libraries") { RoundButton(PcIcons.Add, "Add") { session.newBrushLibrary(); vm.changed() } }
            Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = PocketSize.LibraryInset), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                libraries.forEachIndexed { i, lib ->
                    LibraryCard(lib) {
                        if (!lib.current) session.openBrushLibrary(i.toUInt())
                        vm.changed()
                        detent = Detent.Full
                    }
                }
            }
        } else {
            LibraryPage(vm, session, rev)
        }
    }
}

@Composable
private fun LibraryCard(lib: BrushLibraryInfo, onTap: () -> Unit) {
    val c = LocalPocketColors.current
    val shape = RoundedCornerShape(16.dp)
    Column(
        Modifier.width(173.dp).clip(shape).background(c.row).then(if (lib.current) Modifier.border(2.dp, c.accent, shape) else Modifier)
            .clickable(onClick = onTap).padding(8.dp),
    ) {
        Text(lib.name, color = c.title, fontSize = 13.sp, fontWeight = FontWeight.Bold, maxLines = 1)
        Spacer(Modifier.height(6.dp))
        Row {
            Column(Modifier.width(65.dp)) {
                lib.sets.take(8).forEach { s ->
                    Box(Modifier.padding(bottom = 4.dp).size(65.dp, 23.dp).clip(RoundedCornerShape(6.dp)).background(c.pill), contentAlignment = Alignment.CenterStart) {
                        Text(s.name, Modifier.padding(horizontal = 4.dp), color = c.rowText, fontSize = 9.sp, maxLines = 1)
                    }
                }
            }
            Spacer(Modifier.width(6.dp))
            Column {
                lib.sets.firstOrNull()?.brushes?.take(7)?.forEach { b ->
                    Box(Modifier.padding(bottom = 2.dp).size(86.dp, 29.dp), contentAlignment = Alignment.CenterStart) {
                        Text(b.name, color = c.rowText, fontSize = 9.sp, fontWeight = FontWeight.Bold, maxLines = 1)
                    }
                }
            }
        }
    }
}

/** One library, full height: its name and buttons, the search field, its sets and the set's brushes. */
@Composable
private fun LibraryPage(vm: PocketViewModel, session: CanvasSession, rev: Int) {
    val c = LocalPocketColors.current
    val libraries = remember(rev) { session.brushLibraries() }
    val sets = remember(rev) { session.brushLibrary() }
    val current = remember(rev) { session.currentBrush() }
    var shown by remember(rev) { mutableIntStateOf(current.set.toInt()) }
    SheetHeader(libraries.firstOrNull { it.current }?.name ?: "Brushes") {
        RoundButton(PcIcons.More, "More", size = 44.dp) {}
        RoundButton(PcIcons.Add, "Add", size = 44.dp) { session.newBrush(shown.toUInt()); vm.changed() }
    }
    Box(
        Modifier.padding(horizontal = PocketSize.LibraryInset).fillMaxWidth().height(PocketSize.SearchHeight).clip(RoundedCornerShape(12.dp)).background(c.field),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text("Search", Modifier.padding(start = 36.dp), color = c.secondaryText, fontSize = 17.sp)
    }
    Spacer(Modifier.height(8.dp))
    // opened at the brush in use: its set and it in view, one row under the top
    val density = LocalDensity.current
    val setsScroll = rememberScrollState(with(density) { libraryScroll(current.set.toInt(), PocketSize.SetPitch).roundToPx() })
    Row(Modifier.fillMaxSize()) {
        Column(Modifier.padding(start = PocketSize.LibraryInset).width(PocketSize.SetPillWidth).verticalScroll(setsScroll)) {
            sets.forEachIndexed { i, s ->
                val on = i == shown
                Row(
                    Modifier.padding(bottom = PocketSize.SetPitch - PocketSize.SetPillHeight).size(PocketSize.SetPillWidth, PocketSize.SetPillHeight)
                        .clip(RoundedCornerShape(12.dp)).background(if (on) c.accent else c.pill).clickable { shown = i }.padding(horizontal = 10.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    PcIcons.SetIcons.getOrNull(s.icon.toInt())?.let { Icon(it, null, Modifier.size(22.dp), tint = if (on) c.onAccent else c.glyph) }
                    Spacer(Modifier.width(8.dp))
                    Text(s.name, color = if (on) c.onAccent else c.rowText, fontSize = 14.sp, maxLines = 1)
                }
            }
        }
        Spacer(Modifier.width(23.dp))
        // the brushes' column takes a wider phone's extra width, the sets' keeps its measured width
        val rowWidth = stretched(PocketSize.BrushRowWidth, LocalWidthExtra.current)
        val inUse = if (shown == current.set.toInt()) current.index.toInt() else 0
        val brushesScroll = key(shown) { rememberScrollState(with(density) { libraryScroll(inUse, PocketSize.BrushPitch).roundToPx() }) }
        Column(Modifier.width(rowWidth).verticalScroll(brushesScroll)) {
            sets.getOrNull(shown)?.brushes?.forEach { b ->
                val on = b.set == current.set && b.index == current.index
                BrushRow(session, b.set, b.index, b.name, on, rowWidth) {
                    if (on) vm.open(Panel.Studio) else session.selectBrush(b.set, b.index)
                    vm.changed()
                }
            }
        }
    }
}

@Composable
private fun BrushRow(session: CanvasSession, set: UInt, index: UInt, name: String, on: Boolean, width: Dp, onTap: () -> Unit) {
    val c = LocalPocketColors.current
    // the preview as long as the row, its height kept
    val previewWidth = (398f * width.value / PocketSize.BrushRowWidth.value).toUInt()
    val preview by produceState<ImageBitmap?>(null, set, index, previewWidth) {
        value = withContext(Dispatchers.IO) { session.brushPreview(set, index, previewWidth, 70u)?.toImageBitmap() }
    }
    Column(
        Modifier.padding(bottom = PocketSize.BrushPitch - PocketSize.BrushRowHeight).size(width, PocketSize.BrushRowHeight)
            .clip(RoundedCornerShape(12.dp)).background(if (on) c.accent else androidx.compose.ui.graphics.Color.Transparent).clickable(onClick = onTap).padding(horizontal = 10.dp, vertical = 4.dp),
    ) {
        Text(name, color = if (on) c.onAccent else c.title, fontSize = 12.sp, fontWeight = FontWeight.Bold, maxLines = 1)
        preview?.let { Image(it, name, Modifier.fillMaxWidth().weight(1f), colorFilter = if (on || !c.light) ColorFilter.tint(if (on) c.onAccent else c.glyph) else null) }
    }
}

/** How far a library column opens scrolled to show row [index] ([pitch] apart) one row under its top. */
fun libraryScroll(index: Int, pitch: Dp): Dp = pitch * (index - 1).coerceAtLeast(0)

/** Which of the studio's two brush places is marked: the part the pages show (a plain brush's first). */
fun studioPlaceMarked(place: Int, dual: Boolean, second: Boolean): Boolean = if (dual) (place == 1) == second else place == 0

/** A part's picture in its place, three pixels a point. */
private const val PART_PX_WIDTH = 132u
private const val PART_PX_HEIGHT = 183u

/** A control of the brush studio's settings pane, read from and given to the core by its key. */
sealed class StudioRow {
    class Slider(val key: String, val label: String, val shown: Shown = Shown.Percent) : StudioRow()
    class Toggle(val key: String, val label: String) : StudioRow()
    class Choice(val key: String, val options: List<String>) : StudioRow()
    class Label(val label: String) : StudioRow()
    class Button(val label: String, val act: (CanvasSession) -> Unit) : StudioRow()

    /** The pressure curve, drawn and edited in place. */
    object Curve : StudioRow()

    /** A Shape or Grain source: its picture, opening its editor. */
    class Source(val label: String, val kind: SourceKind) : StudioRow()

    /** Kinds side by side (a glyph and a name each), chosen by their place. */
    class Kinds(val key: String, val options: List<Pair<ImageVector, String>>) : StudioRow()
}

/**
 * How a studio slider's value reads. [Both] runs both ways from 0% in its middle (-100% to Max), as
 * do [Follow] (Max reads as following the stroke) and [Grade] (Max reads as smooth).
 */
enum class Shown { Percent, Both, Follow, Grade, Count, Size, Tip, Movement, Zoom, Charge }

/** Whether a slider shown as [shown] runs both ways (-1..1), filled from its middle. */
fun studioBothWays(shown: Shown): Boolean = shown == Shown.Both || shown == Shown.Follow || shown == Shown.Grade

/** A studio slider's value [v] (0..1) as it reads: a percentage between None and Max, or the setting's own words at its ends. */
fun studioText(v: Float, shown: Shown): String {
    val between = "${(v * 100f).roundToInt().coerceIn(1, 99)}%"
    val belowTop = "${(v * 100f).roundToInt().coerceAtMost(99)}%"
    return when (shown) {
        Shown.Percent -> percentText(v)
        Shown.Both -> if (v >= 1f) "Max" else belowTop
        Shown.Follow -> if (v >= 1f) "Follow stroke" else belowTop
        Shown.Grade -> if (v >= 1f) "Smooth" else belowTop
        Shown.Count -> "${1 + (v * 15f).roundToInt()}"
        Shown.Tip -> if (v <= 0f) "Sharp" else if (v >= 1f) "Blunt" else between
        Shown.Movement -> if (v <= 0f) "Stamp" else if (v >= 1f) "Rolling" else between
        Shown.Zoom -> if (v <= 0f) "Follow size" else if (v >= 1f) "Cropped" else between
        Shown.Charge -> if (v <= 0f) "Disabled" else if (v >= 1f) "Max" else between
        // up to 16 times the brush's own size, on a curve
        Shown.Size -> {
            val size = 16f * v.coerceIn(0f, 1f).toDouble().pow(2.2).toFloat()
            if (v >= 1f) "Max" else if (size <= 0f) "None" else "${(size * 100f).roundToInt()}%"
        }
    }
}

class StudioSection(val title: String?, val rows: List<StudioRow>)

class StudioPage(val name: String, val sections: List<StudioSection>)

private fun sl(key: String, label: String, shown: Shown = Shown.Percent) = StudioRow.Slider(key, label, shown)

/** The phone's brush studio pages, in order, with what each lists (the core's setting keys). */
val POCKET_STUDIO: List<StudioPage> = listOf(
    StudioPage("Stroke path", listOf(StudioSection("Stroke properties", listOf(
        sl("spacing", "Spacing"), sl("spacing_jitter", "Spacing Jitter"), sl("jitter_lateral", "Jitter Lateral"),
        sl("jitter_linear", "Jitter Linear"), sl("falloff", "Fall off"),
    )))),
    StudioPage("Stabilization", listOf(
        StudioSection("StreamLine", listOf(sl("streamline", "Amount"), sl("streamline_pressure", "Pressure"))),
        StudioSection("Stabilization", listOf(sl("stabilization", "Amount"))),
        StudioSection("Motion filtering", listOf(sl("motion_filtering", "Amount"), sl("motion_expression", "Expression"))),
    )),
    StudioPage("Taper", listOf(StudioSection("Pressure taper", listOf(
        StudioRow.Toggle("pen_taper_link", "Link tip sizes"), sl("pen_taper_size", "Size"), sl("pen_taper_opacity", "Opacity"),
        sl("pen_taper_pressure", "Pressure"), sl("pen_taper_tip", "Tip", Shown.Tip),
    )))),
    StudioPage("Shape", listOf(
        StudioSection(null, listOf(StudioRow.Source("Shape Source", SourceKind.SHAPE))),
        StudioSection("Touch properties", listOf(sl("shape_rotation", "Rotation", Shown.Follow))),
        StudioSection("Shape properties", listOf(sl("scatter", "Scatter"), sl("count", "Count", Shown.Count), sl("count_jitter", "Count jitter"))),
    )),
    StudioPage("Grain", listOf(
        StudioSection(null, listOf(StudioRow.Source("Grain Source", SourceKind.GRAIN))),
        StudioSection("Grain behavior", listOf(
            StudioRow.Kinds(GRAIN_BEHAVIOR, listOf(PcIcons.GrainMoving to "Moving", PcIcons.GrainTexturized to "Texturized")),
            sl("grain_movement", "Movement", Shown.Movement), sl("grain_scale", "Scale"), sl("grain_zoom", "Zoom", Shown.Zoom), sl("grain_rotation", "Rotation", Shown.Follow),
        )),
    )),
    StudioPage("Rendering", listOf(
        StudioSection("Rendering mode", listOf(StudioRow.Choice("rendering_mode", listOf("Light Glaze", "Uniformed Glaze", "Intense Glaze", "Heavy Glaze", "Uniform Blending", "Intense Blending")))),
        StudioSection("Blending", listOf(sl("flow", "Flow"))),
    )),
    StudioPage("Wet Mix", listOf(StudioSection("Wet mix", listOf(
        sl("wet_dilution", "Dilution"), sl("wet_charge", "Charge", Shown.Charge), sl("wet_attack", "Attack"), sl("wet_pull", "Pull"), sl("wet_grade", "Grade", Shown.Grade), sl("wet_blur", "Blur"),
    )))),
    StudioPage("Color dynamics", listOf("stamp" to "Stamp color jitter", "stroke" to "Stroke color jitter").map { (p, title) ->
        StudioSection(title, listOf(sl("${p}_hue", "Hue"), sl("${p}_saturation", "Saturation"), sl("${p}_lightness", "Lightness"), sl("${p}_darkness", "Darkness"), sl("${p}_secondary", "Secondary color")))
    }),
    StudioPage("Dynamics", listOf(
        StudioSection("Speed", listOf(sl("speed_size", "Size", Shown.Both), sl("speed_opacity", "Opacity", Shown.Both), sl("speed_spacing", "Spacing"))),
        StudioSection("Jitter", listOf(sl("jitter_size", "Size"), sl("jitter_opacity", "Opacity"))),
    )),
    StudioPage("Pressure", listOf(StudioSection("Pressure", listOf(
        StudioRow.Curve, sl("pressure_size", "Size", Shown.Both), sl("pressure_flow", "Opacity"), sl("pressure_opacity", "Flow", Shown.Both), sl("pressure_bleed", "Bleed"),
    )))),
    StudioPage("Properties", listOf(
        StudioSection("Brush properties", listOf(StudioRow.Toggle("orient_to_screen", "Orient to screen"), sl("smudge_pull", "Smudge Pull"))),
        StudioSection("Brush behavior", listOf(sl("max_size", "Maximum size", Shown.Size), sl("min_size", "Minimum size"), sl("max_opacity", "Maximum opacity"))),
    )),
    StudioPage("Preview", listOf(StudioSection("Preview properties", listOf(
        StudioRow.Toggle("preview_stamp", "Use stamp preview"), sl("preview_size", "Size"), sl("preview_pressure_min", "Pressure Minimum"),
        sl("preview_pressure_scale", "Pressure Scale"),
    )))),
    StudioPage("About this brush", listOf(StudioSection(null, listOf(
        StudioRow.Button("Create new reset point") { it.studioNewResetPoint() },
        StudioRow.Button("Reset brush") { it.studioReset() },
    )))),
)

private val STUDIO_ICONS = listOf(
    PcIcons.StudioStroke, PcIcons.StudioStabilize, PcIcons.StudioTaper, PcIcons.StudioShape, PcIcons.StudioGrain, PcIcons.StudioRendering,
    PcIcons.StudioWet, PcIcons.StudioColor, PcIcons.StudioDynamics, PcIcons.PenPressure, PcIcons.StudioProperties, PcIcons.StudioPreview, PcIcons.StudioAbout,
)

/** Every key the studio's pages read. */
val POCKET_STUDIO_KEYS: List<String> = POCKET_STUDIO.flatMap { p -> p.sections.flatMap { it.rows } }.mapNotNull {
    when (it) {
        is StudioRow.Slider -> it.key
        is StudioRow.Toggle -> it.key
        is StudioRow.Choice -> it.key
        is StudioRow.Kinds -> it.key
        else -> null
    }
}

/** The Grain page's Moving (0) | Texturized (1). */
const val GRAIN_BEHAVIOR = "grain_behavior"

/**
 * The brush studio, the whole screen: the drawing pad above with Cancel and Done at its top
 * right, the pages' icons down the left, the chosen page's settings below the pad.
 */
@Composable
fun BrushStudio(vm: PocketViewModel, session: CanvasSession) {
    val c = LocalPocketColors.current
    val name = remember { session.studioBegin() }
    var page by remember { mutableIntStateOf(0) }
    var tick by remember { mutableIntStateOf(0) }
    var closed by remember { mutableStateOf(false) }
    // the Shape or Grain editor open over the studio
    var editing by remember { mutableStateOf<SourceKind?>(null) }
    // a dual brush: which of its parts the pages show
    val dual = remember { session.studioIsDual() }
    var second by remember { mutableStateOf(session.studioShowsSecond()) }
    DisposableEffect(Unit) { onDispose { if (!closed) session.studioEnd(true) } }
    val values = remember(tick) { POCKET_STUDIO_KEYS.zip(session.studioSettings(POCKET_STUDIO_KEYS)).toMap() }
    fun close(keep: Boolean) {
        closed = true
        session.studioEnd(keep)
        vm.open(null)
        vm.changed()
    }
    val top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    BoxWithConstraints(Modifier.fillMaxSize().background(c.sheet).clickable(enabled = false) {}) {
        val pad by produceState<ImageBitmap?>(null, tick, maxWidth) {
            value = withContext(Dispatchers.IO) { session.studioPreview(720u, 640u)?.toImageBitmap() }
        }
        pad?.let { Image(it, name, Modifier.offset(PocketSize.StudioPaneX, top).size(maxWidth - PocketSize.StudioPaneX, PocketSize.StudioPaneTop - top - 8.dp)) }
        Row(Modifier.align(Alignment.TopEnd).padding(top = top, end = 24.dp), verticalAlignment = Alignment.CenterVertically) {
            // Drawing Pad at 216 and Cancel at 268 (41 × 40 each), Done at 322 on a 390-pt screen
            Row(
                Modifier.padding(top = 2.dp).height(40.dp).clip(CircleShape).background(c.capsule).padding(horizontal = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(11.dp), verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.size(41.dp, 40.dp), contentAlignment = Alignment.Center) { Icon(PcIcons.StudioPad, "Drawing Pad", Modifier.size(24.dp), tint = c.glyph) }
                Box(Modifier.size(41.dp, 40.dp).clickable { close(false) }, contentAlignment = Alignment.Center) { Icon(PcIcons.Cross, "Cancel", Modifier.size(20.dp), tint = c.glyph) }
            }
            Spacer(Modifier.width(9.dp))
            RoundButton(PcIcons.Tick, "Done", size = PocketSize.StudioDone, fill = c.accent, tint = c.onAccent) { close(true) }
        }
        // the brush's two places above the pages (44 × 61 at 46 and 110): a dual brush's parts, the
        // one the pages show marked at its left, a tap showing the other; a plain brush fills the first
        for ((i, y) in listOf(PocketSize.StudioPrimaryTop, PocketSize.StudioSecondaryTop).withIndex()) {
            val part by produceState<ImageBitmap?>(null, tick, dual) {
                value = if (dual) withContext(Dispatchers.IO) { session.studioPartPreview(i == 1, PART_PX_WIDTH, PART_PX_HEIGHT)?.toImageBitmap() } else null
            }
            val marked = studioPlaceMarked(i, dual, second)
            Box(
                Modifier.offset(PocketSize.StudioRailX, top + y).size(PocketSize.StudioBrushWidth, PocketSize.StudioBrushHeight).clip(RoundedCornerShape(8.dp))
                    .background(if (i == 0 || dual) c.row else c.row.copy(alpha = 0.5f)).clickable(enabled = dual) {
                        session.studioShowSecond(i == 1)
                        second = session.studioShowsSecond()
                        tick++
                    },
            ) {
                (if (dual) part else if (i == 0) pad else null)?.let { Image(it, name, Modifier.fillMaxSize()) }
                if (marked) Box(Modifier.size(PocketSize.StudioIndicator, PocketSize.StudioBrushHeight).background(c.accent))
            }
        }
        Column(Modifier.offset(PocketSize.StudioRailX, top + PocketSize.StudioRailTop).fillMaxHeight().verticalScroll(rememberScrollState())) {
            STUDIO_ICONS.forEachIndexed { i, icon ->
                Box(Modifier.padding(bottom = PocketSize.StudioRailPitch - 45.dp).size(PocketSize.StudioRailCell, 45.dp).clickable { page = i }, contentAlignment = Alignment.Center) {
                    if (i == page) Box(Modifier.size(44.dp).clip(CircleShape).background(c.accent))
                    Icon(icon, POCKET_STUDIO[i].name, Modifier.size(34.dp), tint = if (i == page) c.onAccent else c.glyph)
                }
            }
        }
        Column(
            Modifier.offset(PocketSize.StudioPaneX, PocketSize.StudioPaneTop).width(maxWidth - PocketSize.StudioPaneX).fillMaxHeight()
                .verticalScroll(rememberScrollState()).padding(start = PocketSize.StudioSectionX, top = StudioPageSize.Top, bottom = 40.dp),
        ) {
            for (section in POCKET_STUDIO[page].sections) {
                section.title?.let {
                    Box(Modifier.height(StudioPageSize.Head)) {
                        Text(it, Modifier.paddingFromBaseline(top = StudioPageSize.TitleBaseline), color = c.title, fontSize = 20.sp, fontWeight = FontWeight.Bold, maxLines = 1)
                    }
                }
                section.rows.forEachIndexed { i, row ->
                    if (i > 0) Spacer(Modifier.height(StudioPageSize.Spacing))
                    StudioControl(row, values, session, tick, { editing = it }) { tick++ }
                }
                Spacer(Modifier.height(StudioPageSize.Foot))
            }
        }
        editing?.let { kind -> SourceEditor(session, kind) { kept -> editing = null; if (kept) tick++ } }
    }
}

@Composable
private fun StudioControl(row: StudioRow, values: Map<String, Float>, session: CanvasSession, tick: Int, edit: (SourceKind) -> Unit, changed: () -> Unit) {
    val c = LocalPocketColors.current
    when (row) {
        is StudioRow.Slider -> {
            val v = values[row.key] ?: 0f
            StudioSlider(row.label, v, studioText(v, row.shown), studioBothWays(row.shown)) { session.setStudioSetting(row.key, it); changed() }
        }
        is StudioRow.Kinds -> StudioKinds(row.options, kotlin.math.round(values[row.key] ?: 0f).toInt()) { session.setStudioSetting(row.key, it.toFloat()); changed() }
        // its name and switch centred 9 under its top, standing over it
        is StudioRow.Toggle -> Box(Modifier.height(StudioPageSize.ToggleRow)) {
            Row(
                Modifier.offset(y = StudioPageSize.ToggleMiddle - PocketSize.RowHeight / 2).width(stretched(PocketSize.StudioRowWidth, LocalWidthExtra.current)).height(PocketSize.RowHeight),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(row.label, Modifier.weight(1f), color = c.rowText, fontSize = 15.sp)
                PocketSwitch((values[row.key] ?: 0f) >= 0.5f) { session.setStudioSetting(row.key, if (it) 1f else 0f); changed() }
            }
        }
        is StudioRow.Choice -> Column {
            val chosen = kotlin.math.round(values[row.key] ?: 0f).toInt()
            row.options.forEachIndexed { i, o ->
                Row(Modifier.width(stretched(PocketSize.StudioRowWidth, LocalWidthExtra.current)).height(StudioPageSize.ChoiceRow).clickable { session.setStudioSetting(row.key, i.toFloat()); changed() }, verticalAlignment = Alignment.CenterVertically) {
                    Text(o, Modifier.weight(1f).padding(start = StudioPageSize.ChoiceX), color = if (i == chosen) c.accent else c.rowText, fontSize = 15.sp)
                    if (i == chosen) Icon(PcIcons.Tick, null, Modifier.size(20.dp), tint = c.accent)
                }
            }
        }
        StudioRow.Curve -> PressureCurveRow(session, tick, changed)
        is StudioRow.Source -> SourceRow(session, row.kind, row.label, tick) { edit(row.kind) }
        is StudioRow.Label -> Text(row.label, Modifier.height(PocketSize.RowHeight).padding(top = 12.dp), color = c.title, fontSize = 17.sp, fontWeight = FontWeight.Bold)
        is StudioRow.Button -> Text(
            row.label, Modifier.width(stretched(PocketSize.StudioRowWidth, LocalWidthExtra.current)).height(PocketSize.RowHeight).clickable { row.act(session); changed() }.padding(top = 12.dp),
            color = c.accent, fontSize = 17.sp,
        )
    }
}
