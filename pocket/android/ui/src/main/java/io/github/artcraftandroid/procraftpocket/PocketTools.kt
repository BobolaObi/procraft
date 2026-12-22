package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.localized
import io.github.artcraftandroid.procraft.message
import io.github.artcraftandroid.procraft.tr
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.requiredSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.Adjustment
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.SelectKind
import io.github.artcraftandroid.procraft.core.SelectionDisplay
import io.github.artcraftandroid.procraft.core.TextAlignment
import io.github.artcraftandroid.procraft.core.TextInfo
import io.github.artcraftandroid.procraft.core.TransformAction
import io.github.artcraftandroid.procraft.core.TransformKind
import io.github.artcraftandroid.procraft.core.TransformTouch
import io.github.artcraftandroid.procraft.ui.PcIcons
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** The adjustments in the phone's four groups, each with its name. */
val ADJUSTMENT_GROUPS: List<List<Pair<Adjustment, String>>> by localized { listOf(
    listOf(Adjustment.HSB to "Hue, Saturation, Brightness", Adjustment.COLOR_BALANCE to tr("Color Balance"), Adjustment.CURVES to tr("Curves"), Adjustment.GRADIENT_MAP to tr("Gradient Map")),
    listOf(Adjustment.GAUSSIAN_BLUR to tr("Gaussian Blur"), Adjustment.MOTION_BLUR to tr("Motion Blur"), Adjustment.PERSPECTIVE_BLUR to tr("Perspective Blur")),
    listOf(
        Adjustment.NOISE to tr("Noise"), Adjustment.SHARPEN to tr("Sharpen"), Adjustment.BLOOM to tr("Bloom"), Adjustment.GLITCH to tr("Glitch"),
        Adjustment.HALFTONE to tr("Halftone"), Adjustment.CHROMATIC_ABERRATION to tr("Chromatic Aberration"),
    ),
    listOf(Adjustment.LIQUIFY to tr("Liquify"), Adjustment.CLONE to tr("Clone")),
) }

/**
 * A tap on an adjustment: it begins at once; on a text layer ([onTextLayer]) the layer is first
 * made a picture without asking ([rasterize]: its name kept, its words no longer edited), as
 * measured. (Painting on a text layer still asks.)
 */
fun adjustmentTap(onTextLayer: Boolean, rasterize: () -> Unit, begin: () -> Unit) {
    if (onTextLayer) rasterize()
    begin()
}

/**
 * Plugin [id]'s filter begun on the current layer, off the main thread (the core saves the artwork
 * ahead of the first one in a session and compiles the filter): [opened] once its card can show;
 * what stopped it, if anything, told.
 */
fun startPluginFilter(vm: PocketViewModel, session: CanvasSession, id: String, opened: () -> Unit) {
    val dir = (vm.screen as? PocketScreen.Canvas)?.dir
    vm.viewModelScope.launch {
        val why = withContext(Dispatchers.IO) {
            runCatching { session.pluginFilterStart(vm.plugins.plugins, id, dir) }.getOrElse { tr("The filter couldn't start.") }
        }
        why?.let(vm::tell)
        // (the canvas left meanwhile: the session is closed)
        if (vm.session !== session) return@launch
        // the panel closed while it started: nothing would show its card, so it ends, changing nothing
        if (vm.panel != Panel.Adjustments && session.adjustmentShown().adjustment == Adjustment.PLUGIN) {
            session.adjustmentEnd(false)
            vm.changed()
            return@launch
        }
        if (session.adjustmentShown().adjustment == Adjustment.PLUGIN) opened() else session.takeFailure()?.let(vm::tell)
        vm.changed()
    }
}

/** How often an open plugin filter is looked at: one that stopped is closed by the core, which says why. */
const val PLUGIN_FILTER_LOOK_MS = 150L

/**
 * Adjustments: the list in its grouped cards; a tap starts that adjustment on the current layer
 * (nothing, on an empty one; on a text layer, once it is rasterized: [adjustmentTap]) and shows its
 * bar or card at the bottom ([AdjustmentPanel]). While plugins offer filters or actions here, a
 * group of them follows the app's own four ([adjustPluginRows]).
 */
@Composable
fun AdjustmentsSheet(vm: PocketViewModel, session: CanvasSession) {
    var detent by remember { mutableStateOf(Detent.Half) }
    var open by remember { mutableStateOf<Pair<Adjustment, String>?>(null) }
    var ended by remember { mutableStateOf(false) }
    DisposableEffect(open) {
        val was = open
        // Clone open: the cluster's Paint button shows Clone's glyph
        vm.cloning = was?.first == Adjustment.CLONE
        onDispose {
            vm.cloning = false
            // leaving with an adjustment open keeps it, as Done does
            if (was != null && !ended) session.adjustmentEnd(true)
        }
    }
    // an adjustment a QuickMenu button asked for opens at once, as its row's tap opens it
    LaunchedEffect(vm.adjustAsked) {
        val asked = vm.adjustAsked ?: return@LaunchedEffect
        vm.adjustAsked = null
        val a = ADJUSTMENT_GROUPS.flatten().firstOrNull { it.first == asked } ?: return@LaunchedEffect
        if (open == null) {
            adjustmentTap(vm.textLayerInUse(), { vm.rasterizeInUse() }) {
                if (session.adjustmentStart(a.first)) {
                    ended = false
                    open = a
                }
            }
        }
    }
    // a filter layer's settings asked for (just added, or Filter Settings): the card the core opens for them, at once
    LaunchedEffect(vm.filterLayerAsked) {
        if (!vm.filterLayerAsked) return@LaunchedEffect
        vm.filterLayerAsked = false
        if (open != null || !session.filterLayerSettings()) return@LaunchedEffect
        val shown = session.adjustmentShown()
        val opened = filterLayerOpened(shown.adjustment, shown.plugin?.name)
        if (opened == null) {
            session.adjustmentEnd(false)
            return@LaunchedEffect
        }
        ended = false
        open = opened
        vm.changed()
    }
    // a plugin's filter that stopped was closed by the core: its card goes, and why is told
    LaunchedEffect(open) {
        if (open?.first != Adjustment.PLUGIN) return@LaunchedEffect
        while (true) {
            kotlinx.coroutines.delay(PLUGIN_FILTER_LOOK_MS)
            if (session.adjustmentShown().adjustment != null) continue
            session.takeFailure()?.let(vm::tell)
            ended = true
            open = null
            vm.open(null)
            vm.changed()
            break
        }
    }
    val adjusting = open
    if (adjusting == null) {
        // read with the list, so the group follows a plugin turned on or off
        val pluginRows = remember(vm.plugins.list) { adjustPluginRows(vm.plugins.plugins) }
        PocketSheet(detent, { detent = it }, { vm.open(null) }) {
            SheetHeader(tr("Adjustments"), titleX = PocketSize.AdjustmentsTitleX)
            Column(Modifier.verticalScroll(rememberScrollState())) {
                for (group in ADJUSTMENT_GROUPS) {
                    RowGroup {
                        for (a in group) {
                            GroupRow(a.second, onClick = {
                                adjustmentTap(vm.textLayerInUse(), { vm.rasterizeInUse() }) {
                                    if (session.adjustmentStart(a.first)) {
                                        ended = false
                                        open = a
                                    }
                                }
                            })
                        }
                    }
                }
                if (pluginRows.isNotEmpty()) {
                    RowGroup {
                        for (row in pluginRows) {
                            GroupRow(row.label, onClick = {
                                when (row) {
                                    is AdjustPluginRow.Filter -> adjustmentTap(vm.textLayerInUse(), { vm.rasterizeInUse() }) {
                                        startPluginFilter(vm, session, row.id) {
                                            ended = false
                                            open = Adjustment.PLUGIN to row.label
                                        }
                                    }
                                    is AdjustPluginRow.Action -> vm.runPluginAction(row.key)
                                }
                            })
                        }
                    }
                }
            }
        }
    } else {
        AdjustmentPanel(vm, session, adjusting.first, adjusting.second) {
            ended = true
            session.adjustmentEnd(true)
            open = null
            vm.open(null)
            vm.changed()
        }
    }
}

/** The selection kinds, in order (Freehand first chosen). */
val SELECT_KINDS by localized { listOf(SelectKind.AUTOMATIC to tr("Automatic"), SelectKind.FREEHAND to tr("Freehand"), SelectKind.RECTANGLE to tr("Rectangle"), SelectKind.ELLIPSE to tr("Ellipse")) }

/**
 * Selection: a small sheet of the four kinds; pulled up, the six buttons and Feather and Save &
 * Load under them. While open, touches on the canvas select as the core does.
 */
@Composable
fun SelectionSheet(vm: PocketViewModel, session: CanvasSession) {
    var tall by remember { mutableStateOf(false) }
    val selecting = vm.selecting
    val rev = vm.revision
    val selected = remember(rev) { session.hasSelection() }
    DisposableEffect(session) {
        selecting.begin(session)
        onDispose { selecting.end() }
    }
    var page by remember { mutableStateOf(SelectionPage.Tools) }
    // Back on Feather or Save & Load gives the tools back, as the page's own back does
    InnerBack(page != SelectionPage.Tools, vm) { page = SelectionPage.Tools }
    if (page != SelectionPage.Tools) {
        val feather = page == SelectionPage.Feather
        // leaving Feather (Back, the sheet pulled down or closed) makes its feathering one step
        DisposableEffect(page) { onDispose { if (feather) vm.featherDone() } }
        ToolSheet(vm, true, { if (!it) page = SelectionPage.Tools }, SelectionPageSize.Tall) {
            if (feather) {
                FeatherPage(vm.featherAmount, { vm.featherTo(it) }) { page = SelectionPage.Tools }
            } else {
                SavedSelectionsPage(vm.savedSelections, selected, { vm.saveSelection() }, { vm.loadSelection(it) }) { page = SelectionPage.Tools }
            }
        }
        return
    }
    ToolSheet(vm, tall, { tall = it }) {
        Segmented(SELECT_KINDS.map { it.second }, SELECT_KINDS.indexOfFirst { it.first == selecting.kind }, stretched(if (tall) PocketSize.SegmentedTallWidth else PocketSize.SegmentedSmallWidth, LocalWidthExtra.current), if (tall) PocketSize.SegmentedTallHeight else PocketSize.SegmentedSmallHeight) {
            selecting.choose(SELECT_KINDS[it].first)
            vm.changed(lapse = false)
        }
        if (tall) {
            ToolIcons(listOf(
                tool(PcIcons.SelectAdd, true) { selecting.chooseJoin(remove = false); vm.changed(lapse = false) },
                tool(PcIcons.SelectRemove, true) { selecting.chooseJoin(remove = true); vm.changed(lapse = false) },
                tool(PcIcons.Invert, selected) { session.selectInvert(); vm.changed() },
                tool(PcIcons.SelectCopyPaste, selected) { session.copySelectionToLayer(); vm.changed() },
                tool(PcIcons.ColorFill, true) { session.setSelectionDisplay(SelectionDisplay.COLOUR_FILL) },
                tool(PcIcons.ClearSelection, selected || selecting.drawing) { selecting.clear(); vm.changed() },
            ), lit = if (selecting.removes) 1 else 0)
            RowGroup {
                GroupRow(tr("Feather"), enabled = selected, onClick = { vm.featherBegin(); page = SelectionPage.Feather }) { Chevron() }
            }
            RowGroup {
                GroupRow("Save & Load", enabled = selected, onClick = { vm.refreshSavedSelections(); page = SelectionPage.Saved }) { Chevron() }
            }
        }
    }
}

/** The transform kinds, in order (Freeform first chosen). */
val TRANSFORM_KINDS by localized { listOf(TransformKind.FREEFORM to tr("Freeform"), TransformKind.UNIFORM to tr("Uniform"), TransformKind.DISTORT to tr("Distort"), TransformKind.WARP to tr("Warp")) }

/**
 * Transform: a small sheet of the four kinds; pulled up, Snapping, the flips, Rotate 45°, Fit and
 * Reset, then Interpolation. Snapping and Interpolation open their pages in the sheet, Back
 * returning; both kept between runs.
 */
@Composable
fun TransformSheet(vm: PocketViewModel, session: CanvasSession) {
    var tall by remember { mutableStateOf(false) }
    var kind by remember { mutableIntStateOf(0) }
    var page by remember { mutableStateOf(TransformPage.Tools) }
    // Back on Snapping or Interpolation gives the tools back, as the page's own back does
    InnerBack(page != TransformPage.Tools, vm) { page = TransformPage.Tools }
    DisposableEffect(Unit) {
        // the box drawn over the canvas; a warp lays its mesh over what began
        val first = TRANSFORM_KINDS[kind].first
        session.transformSetInterpolation(vm.transformInterpolation)
        session.transformSetGuides(vm.transformGuides)
        vm.showTransform(session.transformBegin()?.let { session.transformSetKind(first) ?: it }, first)
        session.setTouchTransforming(TransformTouch(vm.advancedMesh))
        onDispose {
            session.setTouchTransforming(null)
            // text it distorted or warped is rasterized, and said so
            session.transformEnd(true)?.let { vm.say(it, "") }
            vm.clearTransform()
            vm.changed()
        }
    }
    // a warp's touches take all 16 of its points with the Advanced Mesh, only its corners without
    LaunchedEffect(vm.advancedMesh) { session.setTouchTransforming(TransformTouch(vm.advancedMesh)) }
    fun act(a: TransformAction) {
        vm.showTransform(session.transformApply(a))
        vm.changed()
    }
    if (page != TransformPage.Tools) {
        val snapping = page == TransformPage.Snapping
        ToolSheet(vm, true, { if (!it) page = TransformPage.Tools }, if (snapping) TransformPageSize.SnappingTall else TransformPageSize.InterpolationTall) {
            if (snapping) {
                SnappingPage(vm.transformGuides, { vm.changeTransformGuides(it) }) { page = TransformPage.Tools }
            } else {
                InterpolationPage(vm.transformInterpolation, { vm.chooseInterpolation(it) }) { page = TransformPage.Tools }
            }
        }
        return
    }
    ToolSheet(vm, tall, { tall = it }) {
        Segmented(TRANSFORM_KINDS.map { it.second }, kind, stretched(if (tall) PocketSize.SegmentedTallWidth else PocketSize.SegmentedSmallWidth, LocalWidthExtra.current), if (tall) PocketSize.SegmentedTallHeight else PocketSize.SegmentedSmallHeight) {
            kind = it
            vm.showTransform(session.transformSetKind(TRANSFORM_KINDS[it].first), TRANSFORM_KINDS[it].first)
        }
        if (tall) {
            // a warp has the Advanced Mesh in Snapping's place, blue while on
            val warp = TRANSFORM_KINDS[kind].first == TransformKind.WARP
            val names = transformToolNames(warp)
            ToolIcons(listOf(
                if (warp) tool(PcIcons.AdvancedMesh, true, names[0]) { vm.toggleAdvancedMesh() } else tool(PcIcons.Snapping, true, names[0]) { page = TransformPage.Snapping },
                tool(PcIcons.FlipHorizontal, true, names[1]) { act(TransformAction.FLIP_HORIZONTAL) },
                tool(PcIcons.FlipVertical, true, names[2]) { act(TransformAction.FLIP_VERTICAL) },
                tool(PcIcons.Rotate45, true, names[3]) { act(TransformAction.ROTATE45) },
                tool(PcIcons.FitToCanvas, true, names[4]) { act(TransformAction.FIT_TO_CANVAS) },
                tool(PcIcons.TransformReset, true, names[5]) { act(TransformAction.RESET) },
            ), lit = if (warp && vm.advancedMesh) 0 else -1)
            RowGroup {
                GroupRow(interpolationRowText(vm.transformInterpolation), onClick = { page = TransformPage.Interpolation }) { Chevron() }
            }
        }
    }
}

/** Selection's sheet shows its tools, or the Feather or Save & Load page. */
enum class SelectionPage { Tools, Feather, Saved }

/** Transform's sheet shows its tools, or the Snapping or Interpolation page. */
enum class TransformPage { Tools, Snapping, Interpolation }

/** A tool's sheet: small (only its kinds) or, pulled up, tall ([pageTall] for a page of it). */
@Composable
private fun ToolSheet(vm: PocketViewModel, tall: Boolean, onTall: (Boolean) -> Unit, pageTall: Dp? = null, content: @Composable () -> Unit) {
    val high = pageTall ?: 259.dp
    PocketSheet(
        if (tall) Detent.Half else Detent.Small, { onTall(it == Detent.Half) }, { vm.open(null) },
        detents = listOf(Detent.Small, Detent.Half), height = if (tall) high else 93.dp, cardHeight = if (tall) high else 93.dp,
    ) {
        Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) { content() }
    }
}

/** A button of a tool sheet's row: its glyph, whether it can be used, its name (said aloud) and what it does. */
private class Tool(val icon: ImageVector, val enabled: Boolean, val name: String?, val act: () -> Unit)

private fun tool(icon: ImageVector, enabled: Boolean, name: String? = null, act: () -> Unit) = Tool(icon, enabled, name, act)

/** Transform's row of buttons, pulled up: a warp has the Advanced Mesh where the others have Snapping. */
fun transformToolNames(warp: Boolean): List<String> =
    listOf(if (warp) tr("Advanced Mesh") else tr("Snapping"), tr("Flip Horizontal"), tr("Flip Vertical"), "Rotate 45°", tr("Fit to Canvas"), tr("Reset"))

@Composable
private fun ToolIcons(icons: List<Tool>, lit: Int) {
    val c = LocalPocketColors.current
    val pitch = spread(PocketSize.ToolIconPitch, icons.size, LocalWidthExtra.current)
    Row(Modifier.padding(vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(pitch - PocketSize.ToolIconWidth)) {
        icons.forEachIndexed { i, t ->
            val enabled = t.enabled
            Box(Modifier.size(PocketSize.ToolIconWidth, PocketSize.ToolIconHeight).clickable(enabled = enabled, onClick = t.act), contentAlignment = Alignment.Center) {
                Icon(t.icon, t.name, Modifier.size(36.dp), tint = when {
                    !enabled -> c.glyph.copy(alpha = 0.3f)
                    i == lit -> c.accent
                    else -> c.glyph
                })
            }
        }
    }
}

@Composable
private fun Chevron() {
    Icon(PcIcons.ChevronRight, null, Modifier.size(20.dp), tint = LocalPocketColors.current.secondaryText)
}

/**
 * One row of Actions: a plain one (a tap does it), one with a switch, or one with a value at the
 * right; first in its card, a section's header standing over the card.
 */
sealed class ActionRow(val name: String) {
    class Header(name: String) : ActionRow(name)
    class Plain(name: String, val enabled: Boolean = true, val act: () -> Unit = {}) : ActionRow(name)
    class Switch(name: String, val on: Boolean, val change: (Boolean) -> Unit) : ActionRow(name)
    class Value(name: String, val value: String, val act: () -> Unit = {}) : ActionRow(name)
    class Slider(name: String, val value: Float, val change: (Float) -> Unit) : ActionRow(name)

    /** A value at the right picked from a menu of [choices] that opens at the row, [chosen] checked. */
    class Choice(name: String, val choices: List<String>, val chosen: Int, val pick: (Int) -> Unit) : ActionRow(name)
}

/** Export time-lapse video: all of it, or cut to 30 seconds (a tap beside the alert: neither). */
private fun askTimeLapseLength(vm: PocketViewModel, session: CanvasSession?) {
    val s = session ?: return
    vm.alert = AlertShown(
        tr("Video length"), tr("Export the whole time-lapse, or a 30-second cut of it."), "30 Seconds", danger = false,
        other = tr("Full length"), onOther = { vm.exports.shareTimeLapse(s, vm.timeLapse, null) }, icon = PcIcons.Clock,
    ) { vm.exports.shareTimeLapse(s, vm.timeLapse, TIME_LAPSE_CUT_SECONDS) }
}

/** A cut time-lapse's length, seconds. */
const val TIME_LAPSE_CUT_SECONDS = 30

/** Actions' tabs, in order: Plugins last, after Help (its list in place of rows). */
enum class ActionsTab(private val source: String) {
    Add(message("Add")), Canvas(message("Canvas")), Share(message("Share")), Video(message("Video")), Prefs(message("Prefs")), Help(message("Help")),
    Plugins(message("Plugins"));

    val label get() = tr(source)
}

/** What a row of Actions › Add's first card asks the phone for. */
enum class AddAsk {
    /** The system's document picker, for the kinds of file in [ADD_FILE_TYPES]. */
    Document,

    /** The system's photo picker, pictures only. */
    Photos,

    /** The camera app, writing its picture to [cameraFile]. */
    Camera,

    /** Nothing: new text is made here. */
    Text,
}

/** Actions › Add's first card, in order: each row's name and what it asks for. */
val ADD_ROWS by localized { listOf(tr("Insert a file") to AddAsk.Document, tr("Insert a photo") to AddAsk.Photos, tr("Take a photo") to AddAsk.Camera, tr("Add text") to AddAsk.Text) }

/** What the row (or round button) called [name] asks for, if it is one of Add's. */
fun addAsk(name: String): AddAsk? = ADD_ROWS.firstOrNull { it.first == name }?.second

/** The kinds of file Insert a file offers: pictures and videos (a video's or a moving GIF's frames come in as frames). */
val ADD_FILE_TYPES = listOf("image/*", "video/*")

/**
 * New text on the phone is the tablet's on screen made smaller by this: letters 40.6 points tall
 * and a box 310 points wide (shot 63) where the tablet's are 64 and 488.4, whatever the zoom.
 */
const val NEW_TEXT_SCALE = 0.6345f

/** Of the text styles [faces] (name, weight, slanted), the upright one nearest medium (500): new text's. */
fun mediumStyle(faces: List<Triple<String, Int, Boolean>>): String =
    (faces.filter { !it.third }.ifEmpty { faces }).minByOrNull { kotlin.math.abs(it.second - 500) }?.first ?: "Medium" // i18n: literal

/**
 * New text as Add text makes it, before the core sizes and places it: "Text" in a medium sans
 * ([style]), centred, in the colour in use ([rgb], 0..1 each).
 */
fun newTextInfo(rgb: List<Float>, style: String): TextInfo = TextInfo(
    text = tr("Text"), font = "sans-serif", style = style, size = 0f,
    kerning = 0f, tracking = 0f, leading = 0f, baseline = 0f, opacity = 1f,
    align = TextAlignment.CENTER, underline = false, outline = false, vertical = false, allCaps = false,
    r = rgb.getOrElse(0) { 0f }, g = rgb.getOrElse(1) { 0f }, b = rgb.getOrElse(2) { 0f },
    x = 0f, y = 0f, width = 0f, runs = emptyList(),
)

/**
 * Actions' rows for [tab], in their grouped cards; Add's first card asks for what [add] is given,
 * Help's Advanced settings opens [settings] (the app's settings page, its language among them) and
 * its Share log hands on the app's log ([shareLog]; an app that keeps none has no such row).
 */
fun actionGroups(
    tab: ActionsTab,
    vm: PocketViewModel,
    session: CanvasSession?,
    switchInterface: ((String?) -> Unit)? = null,
    settings: () -> Unit = {},
    shareLog: (() -> Unit)? = null,
    add: (AddAsk) -> Unit = {},
): List<List<ActionRow>> = when (tab) {
    ActionsTab.Add -> listOf(
        ADD_ROWS.map { (name, ask) -> ActionRow.Plain(name) { add(ask) } },
        listOf(
            ActionRow.Plain(tr("Cut")) { vm.cut() },
            ActionRow.Plain(tr("Copy")) { vm.copy() },
            ActionRow.Plain(tr("Copy canvas")) { vm.copyAll() },
            ActionRow.Plain(tr("Paste"), enabled = vm.clipboard != null) { vm.paste() },
        ),
    )
    ActionsTab.Canvas -> {
        // read again whenever the canvas changes (a switch turned)
        val assist = vm.animation
        val guide = vm.guide?.on == true
        listOf(
            listOf(ActionRow.Plain(tr("Crop & Resize")) { vm.beginCrop() }),
            listOf(
                ActionRow.Switch(tr("Animation Assist"), assist != null && !assist.pages) { vm.setAnimationAssist(it) },
                ActionRow.Switch(tr("Page Assist"), assist?.pages == true) { vm.setPageAssist(it) },
                ActionRow.Switch(tr("Drawing Guide"), guide) { vm.setGuideOn(it) },
                ActionRow.Plain(tr("Edit Drawing Guide"), enabled = guide) { vm.openGuideEditor() },
            ),
            listOf(ActionRow.Switch(tr("Reference"), vm.reference.on) { vm.reference.changeOn(it) }),
            listOf(
                ActionRow.Plain(tr("Flip horizontal")) { session?.flipCanvas(true); vm.changed() },
                ActionRow.Plain(tr("Flip vertical")) { session?.flipCanvas(false); vm.changed() },
            ),
            listOf(ActionRow.Plain(tr("Canvas information")) { vm.openCanvasInfo() }),
            pluginRows(vm, io.github.artcraftandroid.procraft.core.PluginPlace.CANVAS),
        ).filter { it.isNotEmpty() }
    }
    // the files plugins make of the artwork end Share Image
    ActionsTab.Share -> shareSections(pluginExportsOf(session), exportsSvgOf(session)).map { (header, rows) ->
        listOf<ActionRow>(ActionRow.Header(header)) + rows.map { row -> ActionRow.Plain(row.label) { shareRow(vm, session, row) } }
    }
    ActionsTab.Video -> listOf(
        listOf(ActionRow.Plain(tr("Time-lapse Replay")) { vm.openReplay() }),
        listOf(ActionRow.Switch(tr("Time-lapse Recording"), vm.timeLapse.recording) { vm.setTimeLapseRecording(it) }),
        listOf(ActionRow.Plain(tr("Export time-lapse video"), enabled = vm.timeLapse.count() > 0) { askTimeLapseLength(vm, session) }),
    )
    ActionsTab.Prefs -> listOfNotNull(
        listOf(
            ActionRow.Switch(tr("Light interface"), vm.lightInterface) { vm.changeLightInterface(it) },
            ActionRow.Switch(tr("Right-hand interface"), vm.rightHanded) { vm.changeRightHanded(it) },
            ActionRow.Switch(tr("Brush Pressure Slider"), vm.pressureSlider) { vm.changePressureSlider(it) },
            ActionRow.Value(tr("Brush scaling"), if (vm.brushOnScreen) tr("Screen") else tr("Canvas")) { vm.brushScalingOpen = true },
        ),
        listOf(ActionRow.Switch(tr("Project canvas"), vm.projectCanvas) { vm.changeProjectCanvas(it) }, ActionRow.Switch(tr("QuickMenu"), vm.quickMenu) { vm.changeQuickMenu(it) }),
        listOf(ActionRow.Switch(tr("Brush cursor"), vm.brushCursor) { vm.changeBrushCursor(it) }),
        listOf(
            ActionRow.Slider(tr("Stabilisation"), vm.stabilisation) { vm.changeInput(stabilisation = it) },
            ActionRow.Slider(tr("Motion Filtering"), vm.motionFiltering) { vm.changeInput(motion = it) },
            ActionRow.Slider(tr("Motion Filtering Expression"), vm.motionExpression) { vm.changeInput(expression = it) },
        ),
        listOf(ActionRow.Switch(tr("Tip Attachment"), vm.tipAttached) { vm.changeInput(tip = it) }),
        listOf(ActionRow.Switch(tr("3D painting with a finger"), vm.modelFingerPaint) { vm.changeModelFingerPaint(it) }),
        listOf(ActionRow.Plain(tr("Delays & Timers")) { vm.delaysOpen = true }),
        // an app carrying the full interface too: the switch to it, the artwork open taken along
        switchInterface?.let { to ->
            listOf(ActionRow.Choice(tr("Interface"), INTERFACE_CHOICES, INTERFACE_SHOWN) { if (interfaceSwitchPicked(it)) vm.leaveForSwitch(to) })
        },
    )
    ActionsTab.Help -> helpRows({ session?.restoreShippedBrushes(); vm.changed() }, settings, shareLog)
    // the plugins' list ([PluginsList]), not rows
    ActionsTab.Plugins -> emptyList()
}

/** Help's rows, in their grouped cards: Share log ends them, where the app keeps a log to hand on ([shareLog]). */
fun helpRows(restoreBrushes: () -> Unit, settings: () -> Unit, shareLog: (() -> Unit)?): List<List<ActionRow>> = listOf(
    listOf(ActionRow.Plain(tr("Restore brush libraries"), act = restoreBrushes)),
    listOfNotNull(
        ActionRow.Plain(tr("Community")),
        ActionRow.Plain(tr("Handbook")),
        ActionRow.Plain(tr("Advanced settings"), act = settings),
        shareLog?.let { ActionRow.Plain(tr("Share log"), act = it) },
    ),
)

private val ACTIONS_ICONS = listOf(PcIcons.TabAdd, PcIcons.TabCanvas, PcIcons.TabShare, PcIcons.TabVideo, PcIcons.TabPrefs, PcIcons.TabHelp, PcIcons.TabPlugins)

/** Actions' tab row in a sheet [room] wide: each tab's width and the pitch they stand at. */
data class ActionsTabs(val width: Dp, val pitch: Dp)

/**
 * Actions' [count] tabs across a sheet [room] wide, 16 in from each side: as measured (64 wide, 68
 * apart, spread where there is more room) where they all fit; where they don't, they share the row
 * evenly, narrower, as far apart as measured. Their icons keep their size.
 */
fun actionsTabs(room: Dp, count: Int = ActionsTab.entries.size): ActionsTabs {
    val gap = PocketSize.ActionsTabPitch - PocketSize.ActionsTabWidth
    val shared = (room - 16.dp * 2 - gap * (count - 1)) / count
    if (shared < PocketSize.ActionsTabWidth) return ActionsTabs(shared, shared + gap)
    return ActionsTabs(PocketSize.ActionsTabWidth, spreadPitch(room, 16.dp, PocketSize.ActionsTabWidth, count, PocketSize.ActionsTabPitch))
}

/** The room a tab's name has: its tab, less a little each side so names never touch. */
fun actionsTabLabelRoom(tab: Dp): Dp = tab - ACTIONS_TAB_LABEL_INSET * 2
val ACTIONS_TAB_LABEL_INSET = 2.dp

/** A tab's name: 11 at most, or smaller in quarter steps, just enough, to fit its tab whole; never under 4. */
val ACTIONS_TAB_LABEL_MOST = 11.sp
val ACTIONS_TAB_LABEL_LEAST = 4.sp

/** A tab's name under its icon, in [room]: as big as fits, up to [ACTIONS_TAB_LABEL_MOST]; never cut or wrapped. */
@Composable
fun ActionsTabName(
    label: String,
    color: Color,
    room: Dp,
    modifier: Modifier = Modifier,
    onTextLayout: (androidx.compose.ui.text.TextLayoutResult) -> Unit = {},
) {
    androidx.compose.foundation.text.BasicText(
        label,
        modifier.widthIn(max = room),
        style = androidx.compose.material3.LocalTextStyle.current.copy(color = color),
        maxLines = 1,
        onTextLayout = onTextLayout,
        autoSize = androidx.compose.foundation.text.TextAutoSize.StepBased(minFontSize = ACTIONS_TAB_LABEL_LEAST, maxFontSize = ACTIONS_TAB_LABEL_MOST, stepSize = 0.25.sp),
    )
}

/**
 * The app's settings page, as Android's page for the app links to it (the app that hosts this
 * interface gives it, its language among its settings); none there, nothing opens.
 */
fun openAppSettings(context: android.content.Context) {
    val settings = android.content.Intent(android.content.Intent.ACTION_APPLICATION_PREFERENCES).setPackage(context.packageName)
    runCatching { context.startActivity(settings) }
}

/** Actions: its title, the seven tabs across, and the chosen tab's rows in grouped cards (Plugins': the plugins' list). */
@Composable
fun ActionsSheet(vm: PocketViewModel, session: CanvasSession) {
    val c = LocalPocketColors.current
    var detent by remember { mutableStateOf(Detent.Half) }
    var tab by remember { mutableStateOf(ActionsTab.Add) }
    // Add's pickers and the camera: what comes back goes on a new layer
    val context = LocalContext.current
    val pickFile = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri -> uri?.let { vm.insertPicture(it) } }
    val pickPhoto = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri -> uri?.let { vm.insertPicture(it) } }
    val photo = remember { runCatching { cameraUri(context) }.getOrNull() }
    val takePhoto = rememberLauncherForActivityResult(ActivityResultContracts.TakePicture()) { taken -> if (taken) photo?.let { vm.insertPicture(it) } }
    fun add(ask: AddAsk) {
        when (ask) {
            AddAsk.Document -> runCatching { pickFile.launch(ADD_FILE_TYPES.toTypedArray()) }
            AddAsk.Photos -> runCatching { pickPhoto.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageAndVideo)) }
            AddAsk.Camera -> if (photo == null || runCatching { takePhoto.launch(photo) }.isFailure) vm.say(tr("Take a photo"), tr("no camera app is available"))
            AddAsk.Text -> vm.addText()
        }
    }
    PocketSheet(detent, { detent = it }, { vm.open(null) }) {
        SheetHeader(tr("Actions"), titleX = PocketSize.SheetTitleInset) { RoundButton(PcIcons.MenuPhoto, tr("Insert a photo")) { addAsk(tr("Insert a photo"))?.let { add(it) } } }
        BoxWithConstraints(Modifier.fillMaxWidth()) {
        val across = actionsTabs(maxWidth)
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(across.pitch - across.width)) {
            ActionsTab.entries.forEachIndexed { i, t ->
                Column(
                    Modifier.size(across.width, PocketSize.ActionsTabHeight).clip(SmoothCornerShape(12.dp))
                        .background(if (t == tab) c.tabSelected else Color.Transparent).clickable { tab = t },
                    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
                ) {
                    Icon(ACTIONS_ICONS[i], t.label, Modifier.requiredSize(28.dp), tint = if (t == tab) c.accent else c.glyph)
                    ActionsTabName(t.label, if (t == tab) c.accent else c.rowText, actionsTabLabelRoom(across.width))
                }
            }
        }
        }
        Spacer(Modifier.height(8.dp))
        Column(Modifier.verticalScroll(rememberScrollState())) {
            if (tab == ActionsTab.Plugins) PluginsList(vm)
            for (group in actionGroups(tab, vm, session, LocalInterfaceSwitch.current, { openAppSettings(context) }, LocalShareLog.current) { add(it) }) {
                (group.firstOrNull() as? ActionRow.Header)?.let { SectionHeader(it.name) }
                RowGroup {
                    for (row in group) {
                        when (row) {
                            is ActionRow.Header -> {}
                            is ActionRow.Plain -> GroupRow(row.name, enabled = row.enabled, onClick = { row.act(); vm.changed() })
                            is ActionRow.Switch -> GroupRow(row.name) { PocketSwitch(row.on) { row.change(it) } }
                            is ActionRow.Value -> GroupRow(row.name, onClick = row.act) { Text(row.value, color = c.accent, fontSize = 17.sp) }
                            is ActionRow.Slider -> Box(Modifier.padding(horizontal = 16.dp, vertical = 2.dp)) {
                                SliderRow(row.name, row.value, width = Dp.Unspecified) { row.change(it) }
                            }
                            is ActionRow.Choice -> ChoiceRow(row)
                        }
                    }
                }
            }
        }
    }
}
