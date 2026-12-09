package io.github.artcraftandroid.procraftpocket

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
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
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
import io.github.artcraftandroid.procraft.core.Interpolation
import io.github.artcraftandroid.procraft.core.SelectKind
import io.github.artcraftandroid.procraft.core.SelectTouch
import io.github.artcraftandroid.procraft.core.SelectionDisplay
import io.github.artcraftandroid.procraft.core.SelectionJoin
import io.github.artcraftandroid.procraft.core.TextAlignment
import io.github.artcraftandroid.procraft.core.TextInfo
import io.github.artcraftandroid.procraft.core.TransformAction
import io.github.artcraftandroid.procraft.core.TransformKind
import io.github.artcraftandroid.procraft.core.TransformTouch
import io.github.artcraftandroid.procraft.ui.PcIcons

/** The adjustments in the phone's four groups, each with its name. */
val ADJUSTMENT_GROUPS: List<List<Pair<Adjustment, String>>> = listOf(
    listOf(Adjustment.HSB to "Hue, Saturation, Brightness", Adjustment.COLOR_BALANCE to "Color Balance", Adjustment.CURVES to "Curves", Adjustment.GRADIENT_MAP to "Gradient Map"),
    listOf(Adjustment.GAUSSIAN_BLUR to "Gaussian Blur", Adjustment.MOTION_BLUR to "Motion Blur", Adjustment.PERSPECTIVE_BLUR to "Perspective Blur"),
    listOf(
        Adjustment.NOISE to "Noise", Adjustment.SHARPEN to "Sharpen", Adjustment.BLOOM to "Bloom", Adjustment.GLITCH to "Glitch",
        Adjustment.HALFTONE to "Halftone", Adjustment.CHROMATIC_ABERRATION to "Chromatic Aberration",
    ),
    listOf(Adjustment.LIQUIFY to "Liquify", Adjustment.CLONE to "Clone"),
)

/**
 * Adjustments: the list in its grouped cards; a tap starts that adjustment on the current layer
 * (nothing, on an empty one) and shows its bar or card at the bottom ([AdjustmentPanel]).
 */
@Composable
fun AdjustmentsSheet(vm: PocketViewModel, session: CanvasSession) {
    var detent by remember { mutableStateOf(Detent.Half) }
    var open by remember { mutableStateOf<Pair<Adjustment, String>?>(null) }
    var ended by remember { mutableStateOf(false) }
    DisposableEffect(open) {
        val was = open
        // leaving with an adjustment open keeps it, as Done does
        onDispose { if (was != null && !ended) session.adjustmentEnd(true) }
    }
    val adjusting = open
    if (adjusting == null) {
        PocketSheet(detent, { detent = it }, { vm.open(null) }) {
            SheetHeader("Adjustments")
            Column(Modifier.verticalScroll(rememberScrollState())) {
                for (group in ADJUSTMENT_GROUPS) {
                    RowGroup {
                        for (a in group) GroupRow(a.second, onClick = { if (session.adjustmentStart(a.first)) { ended = false; open = a } })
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
val SELECT_KINDS = listOf(SelectKind.AUTOMATIC to "Automatic", SelectKind.FREEHAND to "Freehand", SelectKind.RECTANGLE to "Rectangle", SelectKind.ELLIPSE to "Ellipse")

/**
 * Selection: a small sheet of the four kinds; pulled up, the six buttons and Feather and Save &
 * Load under them. While open, touches on the canvas select as the core does.
 */
@Composable
fun SelectionSheet(vm: PocketViewModel, session: CanvasSession) {
    var tall by remember { mutableStateOf(false) }
    var kind by remember { mutableIntStateOf(1) }
    var removing by remember { mutableStateOf(false) }
    val rev = vm.revision
    val selected = remember(rev) { session.hasSelection() }
    val join = if (removing && selected) SelectionJoin.REMOVE else SelectionJoin.ADD
    DisposableEffect(kind, join) {
        session.setTouchSelecting(SelectTouch(SELECT_KINDS[kind].first, join, 0.5f))
        onDispose { session.setTouchSelecting(null) }
    }
    DisposableEffect(Unit) { onDispose { session.closeSelectionTool(false) } }
    ToolSheet(vm, tall, { tall = it }) {
        Segmented(SELECT_KINDS.map { it.second }, kind, stretched(if (tall) PocketSize.SegmentedTallWidth else PocketSize.SegmentedSmallWidth, LocalWidthExtra.current), if (tall) PocketSize.SegmentedTallHeight else PocketSize.SegmentedSmallHeight) { kind = it }
        if (tall) {
            ToolIcons(listOf(
                tool(PcIcons.SelectAdd, true) { removing = false },
                tool(PcIcons.SelectRemove, true) { removing = true },
                tool(PcIcons.Invert, selected) { session.selectInvert(); vm.changed() },
                tool(PcIcons.SelectCopyPaste, selected) { session.copySelectionToLayer(); vm.changed() },
                tool(PcIcons.ColorFill, true) { session.setSelectionDisplay(SelectionDisplay.COLOUR_FILL) },
                tool(PcIcons.ClearSelection, selected) { session.selectNone(); vm.changed() },
            ), lit = if (removing) 1 else 0)
            RowGroup { GroupRow("Feather", enabled = selected) { Chevron() } }
            RowGroup { GroupRow("Save & Load", enabled = selected) { Chevron() } }
        }
    }
}

/** The transform kinds, in order (Freeform first chosen). */
val TRANSFORM_KINDS = listOf(TransformKind.FREEFORM to "Freeform", TransformKind.UNIFORM to "Uniform", TransformKind.DISTORT to "Distort", TransformKind.WARP to "Warp")

/** Transform: a small sheet of the four kinds; pulled up, Snapping, the flips, Rotate 45°, Fit and Reset, then Interpolation. */
@Composable
fun TransformSheet(vm: PocketViewModel, session: CanvasSession) {
    var tall by remember { mutableStateOf(false) }
    var kind by remember { mutableIntStateOf(0) }
    var interpolation by remember { mutableStateOf(Interpolation.BILINEAR) }
    DisposableEffect(Unit) {
        // the box drawn over the canvas; a warp lays its mesh over what began
        val first = TRANSFORM_KINDS[kind].first
        vm.showTransform(session.transformBegin()?.let { session.transformSetKind(first) ?: it }, first)
        session.setTouchTransforming(TransformTouch(false))
        onDispose {
            session.setTouchTransforming(null)
            session.transformEnd(true)
            vm.clearTransform()
            vm.changed()
        }
    }
    fun act(a: TransformAction) {
        vm.showTransform(session.transformApply(a))
        vm.changed()
    }
    ToolSheet(vm, tall, { tall = it }) {
        Segmented(TRANSFORM_KINDS.map { it.second }, kind, stretched(if (tall) PocketSize.SegmentedTallWidth else PocketSize.SegmentedSmallWidth, LocalWidthExtra.current), if (tall) PocketSize.SegmentedTallHeight else PocketSize.SegmentedSmallHeight) {
            kind = it
            vm.showTransform(session.transformSetKind(TRANSFORM_KINDS[it].first), TRANSFORM_KINDS[it].first)
        }
        if (tall) {
            ToolIcons(listOf(
                tool(PcIcons.Snapping, true) {},
                tool(PcIcons.FlipHorizontal, true) { act(TransformAction.FLIP_HORIZONTAL) },
                tool(PcIcons.FlipVertical, true) { act(TransformAction.FLIP_VERTICAL) },
                tool(PcIcons.Rotate45, true) { act(TransformAction.ROTATE45) },
                tool(PcIcons.FitToCanvas, true) { act(TransformAction.FIT_TO_CANVAS) },
                tool(PcIcons.TransformReset, true) { act(TransformAction.RESET) },
            ), lit = -1)
            RowGroup {
                GroupRow("Interpolation: ${interpolation.name.lowercase().replaceFirstChar { it.uppercase() }}", onClick = {
                    interpolation = Interpolation.entries[(interpolation.ordinal + 1) % Interpolation.entries.size]
                    session.transformSetInterpolation(interpolation)
                }) { Chevron() }
            }
        }
    }
}

/** A tool's sheet: small (only its kinds) or, pulled up, tall. */
@Composable
private fun ToolSheet(vm: PocketViewModel, tall: Boolean, onTall: (Boolean) -> Unit, content: @Composable () -> Unit) {
    PocketSheet(
        if (tall) Detent.Half else Detent.Small, { onTall(it == Detent.Half) }, { vm.open(null) },
        detents = listOf(Detent.Small, Detent.Half), height = if (tall) 259.dp else 93.dp, cardHeight = if (tall) 259.dp else 93.dp,
    ) {
        Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) { content() }
    }
}

private fun tool(icon: ImageVector, enabled: Boolean, act: () -> Unit) = Triple(icon, enabled, act)

@Composable
private fun ToolIcons(icons: List<Triple<ImageVector, Boolean, () -> Unit>>, lit: Int) {
    val c = LocalPocketColors.current
    val pitch = spread(PocketSize.ToolIconPitch, icons.size, LocalWidthExtra.current)
    Row(Modifier.padding(vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(pitch - PocketSize.ToolIconWidth)) {
        icons.forEachIndexed { i, (icon, enabled, act) ->
            Box(Modifier.size(PocketSize.ToolIconWidth, PocketSize.ToolIconHeight).clickable(enabled = enabled, onClick = act), contentAlignment = Alignment.Center) {
                Icon(icon, null, Modifier.size(36.dp), tint = when {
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

/** One row of Actions: a plain one (a tap does it), one with a switch, or one with a value at the right. */
sealed class ActionRow(val name: String) {
    class Plain(name: String, val enabled: Boolean = true, val act: () -> Unit = {}) : ActionRow(name)
    class Switch(name: String, val on: Boolean, val change: (Boolean) -> Unit) : ActionRow(name)
    class Value(name: String, val value: String, val act: () -> Unit = {}) : ActionRow(name)
    class Slider(name: String, val value: Float, val change: (Float) -> Unit) : ActionRow(name)
}

/** Actions' tabs, in order. */
enum class ActionsTab(val label: String) { Add("Add"), Canvas("Canvas"), Share("Share"), Video("Video"), Prefs("Prefs"), Help("Help") }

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
val ADD_ROWS = listOf("Insert a file" to AddAsk.Document, "Insert a photo" to AddAsk.Photos, "Take a photo" to AddAsk.Camera, "Add text" to AddAsk.Text)

/** What the row (or round button) called [name] asks for, if it is one of Add's. */
fun addAsk(name: String): AddAsk? = ADD_ROWS.firstOrNull { it.first == name }?.second

/** The kinds of file Insert a file offers: pictures (a moving GIF's frames come in as frames). */
val ADD_FILE_TYPES = listOf("image/*")

/** Of the text styles [faces] (name, weight, slanted), the upright one nearest medium (500): new text's. */
fun mediumStyle(faces: List<Triple<String, Int, Boolean>>): String =
    (faces.filter { !it.third }.ifEmpty { faces }).minByOrNull { kotlin.math.abs(it.second - 500) }?.first ?: "Medium"

/**
 * New text as Add text makes it, before the core sizes and places it: "Text" in a medium sans
 * ([style]), centred, in the colour in use ([rgb], 0..1 each).
 */
fun newTextInfo(rgb: List<Float>, style: String): TextInfo = TextInfo(
    text = "Text", font = "sans-serif", style = style, size = 0f,
    kerning = 0f, tracking = 0f, leading = 0f, baseline = 0f, opacity = 1f,
    align = TextAlignment.CENTER, underline = false, outline = false, vertical = false, allCaps = false,
    r = rgb.getOrElse(0) { 0f }, g = rgb.getOrElse(1) { 0f }, b = rgb.getOrElse(2) { 0f },
    x = 0f, y = 0f, width = 0f, runs = emptyList(),
)

/** Actions' rows for [tab], in their grouped cards; Add's first card asks for what [add] is given. */
fun actionGroups(tab: ActionsTab, vm: PocketViewModel, session: CanvasSession?, add: (AddAsk) -> Unit = {}): List<List<ActionRow>> = when (tab) {
    ActionsTab.Add -> listOf(
        ADD_ROWS.map { (name, ask) -> ActionRow.Plain(name) { add(ask) } },
        listOf(
            ActionRow.Plain("Cut") { vm.cut() },
            ActionRow.Plain("Copy") { vm.copy() },
            ActionRow.Plain("Copy canvas") { vm.copyAll() },
            ActionRow.Plain("Paste", enabled = vm.clipboard != null) { vm.paste() },
        ),
    )
    ActionsTab.Canvas -> {
        // read again whenever the canvas changes (a switch turned)
        val assist = vm.animation
        val guide = vm.guide?.on == true
        listOf(
            listOf(ActionRow.Plain("Crop & Resize") { vm.beginCrop() }),
            listOf(
                ActionRow.Switch("Animation Assist", assist != null && !assist.pages) { vm.setAnimationAssist(it) },
                ActionRow.Switch("Page Assist", assist?.pages == true) { vm.setPageAssist(it) },
                ActionRow.Switch("Drawing Guide", guide) { vm.setGuideOn(it) },
                ActionRow.Plain("Edit Drawing Guide", enabled = guide) { vm.openGuideEditor() },
            ),
            listOf(ActionRow.Switch("Reference", vm.reference.on) { vm.reference.changeOn(it) }),
            listOf(
                ActionRow.Plain("Flip horizontal") { session?.flipCanvas(true); vm.changed() },
                ActionRow.Plain("Flip vertical") { session?.flipCanvas(false); vm.changed() },
            ),
            listOf(ActionRow.Plain("Canvas information") { vm.openCanvasInfo() }),
        )
    }
    ActionsTab.Share -> listOf(
        listOf("ProCraft", "PSD", "PDF", "JPEG", "PNG", "TIFF").map { ActionRow.Plain(it) },
        listOf("PDF", "PNG Files", "Animated GIF", "Animated PNG", "Animated MP4", "Animated HEVC").map { ActionRow.Plain(it) },
    )
    ActionsTab.Video -> listOf(
        listOf(ActionRow.Plain("Time-lapse Replay") { vm.openReplay() }),
        listOf(ActionRow.Switch("Time-lapse Recording", vm.timeLapse.recording) { vm.setTimeLapseRecording(it) }),
        listOf(ActionRow.Plain("Export time-lapse video")),
    )
    ActionsTab.Prefs -> listOf(
        listOf(
            ActionRow.Switch("Light interface", vm.lightInterface) { vm.changeLightInterface(it) },
            ActionRow.Switch("Right-hand interface", vm.rightHanded) { vm.changeRightHanded(it) },
            ActionRow.Switch("Brush Pressure Slider", vm.pressureSlider) { vm.changePressureSlider(it) },
            ActionRow.Value("Brush scaling", if (vm.brushOnScreen) "Screen" else "Canvas") { vm.brushScalingOpen = true },
        ),
        listOf(ActionRow.Switch("Project canvas", false) {}, ActionRow.Switch("QuickMenu", false) {}),
        listOf(ActionRow.Switch("Brush cursor", false) {}),
        listOf(
            ActionRow.Slider("Stabilisation", vm.stabilisation) { vm.changeInput(stabilisation = it) },
            ActionRow.Slider("Motion Filtering", vm.motionFiltering) { vm.changeInput(motion = it) },
            ActionRow.Slider("Motion Filtering Expression", vm.motionExpression) { vm.changeInput(expression = it) },
        ),
        listOf(ActionRow.Switch("Tip Attachment", vm.tipAttached) { vm.changeInput(tip = it) }),
        listOf(ActionRow.Plain("Delays & Timers") { vm.delaysOpen = true }),
    )
    ActionsTab.Help -> listOf(
        listOf(ActionRow.Plain("Restore brush libraries") { session?.restoreShippedBrushes(); vm.changed() }),
        listOf(ActionRow.Plain("Community"), ActionRow.Plain("Handbook"), ActionRow.Plain("Advanced settings")),
    )
}

private val ACTIONS_ICONS = listOf(PcIcons.TabAdd, PcIcons.TabCanvas, PcIcons.TabShare, PcIcons.TabVideo, PcIcons.TabPrefs, PcIcons.TabHelp)

/** Actions: its title, the six tabs across, and the chosen tab's rows in grouped cards. */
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
            AddAsk.Photos -> runCatching { pickPhoto.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
            AddAsk.Camera -> if (photo == null || runCatching { takePhoto.launch(photo) }.isFailure) vm.say("Take a photo", "no camera app is available")
            AddAsk.Text -> vm.addText()
        }
    }
    PocketSheet(detent, { detent = it }, { vm.open(null) }) {
        SheetHeader("Actions") { RoundButton(PcIcons.MenuPhoto, "Insert a photo") { addAsk("Insert a photo")?.let { add(it) } } }
        BoxWithConstraints(Modifier.fillMaxWidth()) {
        val pitch = spreadPitch(maxWidth, 16.dp, PocketSize.ActionsTabWidth, ActionsTab.entries.size, PocketSize.ActionsTabPitch)
        Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(pitch - PocketSize.ActionsTabWidth)) {
            ActionsTab.entries.forEachIndexed { i, t ->
                Column(
                    Modifier.size(PocketSize.ActionsTabWidth, PocketSize.ActionsTabHeight).clip(RoundedCornerShape(12.dp))
                        .background(if (t == tab) c.tabSelected else Color.Transparent).clickable { tab = t },
                    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center,
                ) {
                    Icon(ACTIONS_ICONS[i], t.label, Modifier.size(28.dp), tint = if (t == tab) c.accent else c.glyph)
                    Text(t.label, color = if (t == tab) c.accent else c.rowText, fontSize = 11.sp)
                }
            }
        }
        }
        Spacer(Modifier.height(8.dp))
        Column(Modifier.verticalScroll(rememberScrollState())) {
            for (group in actionGroups(tab, vm, session) { add(it) }) {
                RowGroup {
                    for (row in group) {
                        when (row) {
                            is ActionRow.Plain -> GroupRow(row.name, enabled = row.enabled, onClick = { row.act(); vm.changed() })
                            is ActionRow.Switch -> GroupRow(row.name) { PocketSwitch(row.on) { row.change(it) } }
                            is ActionRow.Value -> GroupRow(row.name, onClick = row.act) { Text(row.value, color = c.accent, fontSize = 17.sp) }
                            is ActionRow.Slider -> Box(Modifier.padding(horizontal = 16.dp, vertical = 2.dp)) {
                                SliderRow(row.name, row.value, width = Dp.Unspecified) { row.change(it) }
                            }
                        }
                    }
                }
            }
        }
    }
}
