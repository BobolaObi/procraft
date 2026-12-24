package io.github.artcraftandroid.procraftpocket

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.collapse
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.expand
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.DpOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.PanelBrush
import io.github.artcraftandroid.procraft.core.PanelRow
import io.github.artcraftandroid.procraft.core.PluginBadge
import io.github.artcraftandroid.procraft.core.PluginAction
import io.github.artcraftandroid.procraft.core.PluginChoice
import io.github.artcraftandroid.procraft.core.PluginMenuPlace
import io.github.artcraftandroid.procraft.tr
import io.github.artcraftandroid.procraft.core.PluginControl
import io.github.artcraftandroid.procraft.core.PluginInfo
import io.github.artcraftandroid.procraft.core.PluginSource
import io.github.artcraftandroid.procraft.core.PluginKind
import io.github.artcraftandroid.procraft.core.PluginPanel
import io.github.artcraftandroid.procraft.core.PluginPicture
import io.github.artcraftandroid.procraft.core.PluginTexture
import io.github.artcraftandroid.procraft.core.PluginPlace
import io.github.artcraftandroid.procraft.core.PluginSlider
import io.github.artcraftandroid.procraft.core.Plugins
import io.github.artcraftandroid.procraft.core.filterLayerBadge
import io.github.artcraftandroid.procraft.core.pluginKindBadge
import io.github.artcraftandroid.procraft.core.trianglePicture
import io.github.artcraftandroid.procraft.core.trianglePoint
import io.github.artcraftandroid.procraft.core.triangleSv
import io.github.artcraftandroid.procraft.ui.Folding
import io.github.artcraftandroid.procraft.ui.FootEnd
import io.github.artcraftandroid.procraft.ui.FootStart
import io.github.artcraftandroid.procraft.ui.PcIcons
import io.github.artcraftandroid.procraft.ui.PluginFolds
import io.github.artcraftandroid.procraft.ui.pluginActs
import io.github.artcraftandroid.procraft.ui.pluginHasSettings
import io.github.artcraftandroid.procraft.ui.RingBrush
import io.github.artcraftandroid.procraft.ui.RingColour
import io.github.artcraftandroid.procraft.ui.ringItem
import io.github.artcraftandroid.procraft.ui.ringMiddle
import io.github.artcraftandroid.procraft.ui.ringPlace
import io.github.artcraftandroid.procraft.ui.ringRadius
import io.github.artcraftandroid.procraft.ui.ringReach
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The plugins' rows for [place] in an Actions tab: their actions, and their switches there, while they are on. */
fun pluginRows(vm: PocketViewModel, place: PluginPlace): List<ActionRow> {
    // read with the list, so the rows follow a plugin turned on or off
    vm.plugins.list
    val p = vm.plugins.plugins
    val actions = runCatching { p.actionsIn(place) }.getOrDefault(emptyList()).map { a -> ActionRow.Plain(a.label) { vm.runPluginAction(a.key) } }
    val switches = runCatching { p.controlsIn(place) }.getOrDefault(emptyList()).mapNotNull { c ->
        (c as? PluginControl.Switch)?.control?.let { s -> ActionRow.Switch(s.label, s.on) { on -> vm.plugins.setSwitch(s.key, on) } }
    }
    return switches + actions
}

/** The plugins' actions shown at [place] (a layer's options, Layer Actions), while they are on, as menu rows that run them. */
fun pluginMenuItems(vm: PocketViewModel, place: PluginPlace): List<MenuItem> =
    runCatching { vm.plugins.plugins.actionsIn(place) }.getOrDefault(emptyList()).map { a -> MenuItem(a.label) { vm.runPluginAction(a.key) } }

/** A row of the menu Layers' + opens once plugins add kinds of layer or filter layers. */
sealed interface NewLayerRow {
    val label: String

    /** A layer of the app's own. */
    data object Plain : NewLayerRow {
        override val label: String get() = tr("Layer")
    }

    /** A layer of a plugin's kind [key]. */
    data class Kind(val key: String, override val label: String) : NewLayerRow

    /** A filter layer: which filter is picked next. */
    data object Filter : NewLayerRow {
        override val label: String get() = tr("Filter Layer")
    }
}

/** What Layers' + offers: a layer, then each plugin kind, then Filter Layer while any filter can be one; none (+ adds a layer at once) while plugins add neither. */
fun newLayerRows(p: Plugins): List<NewLayerRow> {
    val kinds = runCatching { p.layerKinds() }.getOrDefault(emptyList())
    val filters = runCatching { p.layerFilters() }.getOrDefault(emptyList())
    if (kinds.isEmpty() && filters.isEmpty()) return emptyList()
    return listOf(NewLayerRow.Plain) + kinds.map { NewLayerRow.Kind(it.key, it.label) } + listOfNotNull(NewLayerRow.Filter.takeIf { filters.isNotEmpty() })
}

/**
 * What + 's menu shows in [row]'s glyph place, as the layers it adds show on their thumbnails: a plugin kind's badge
 * ([kindBadge]: the one its manifest draws, or a plug), the filter layers' for Filter Layer ([filterBadge]); none for a
 * layer of the app's own, or a kind no plugin adds now.
 */
fun newLayerBadge(
    row: NewLayerRow,
    p: Plugins,
    kindBadge: (PluginKind) -> PluginBadge = ::pluginKindBadge,
    filterBadge: () -> PluginBadge = ::filterLayerBadge,
): PluginBadge? = when (row) {
    NewLayerRow.Plain -> null
    is NewLayerRow.Kind -> runCatching { p.layerKinds().firstOrNull { it.key == row.key }?.let(kindBadge) }.getOrNull()
    NewLayerRow.Filter -> runCatching { filterBadge() }.getOrNull()
}

/**
 * Classic's square as a plugin has it in place of the app's own ([classicSquare]): its [picture] for a hue, so many pixels
 * square (premultiplied RGBA; none while it can't be drawn), the saturation and brightness a touch at a point [pick]s
 * (points 0..1 across and down), the [point] a colour's knob sits at, and, while it has the hue on a ring of its own, the
 * [hue] a touch starting at a point picks and the [huePoint] the hue's knob sits at (none: the hue slider has the hue).
 */
class ClassicSquare(
    val picture: (hue: Float, side: Int) -> ByteArray?,
    val pick: (x: Float, y: Float) -> List<Float>?,
    val point: (s: Float, v: Float) -> List<Float>?,
    val hue: (x: Float, y: Float) -> Float? = { _, _ -> null },
    val huePoint: (h: Float) -> List<Float>? = { null },
)

/** The core's triangle for Classic's square: its picture for a hue, the colour at a point, a colour's point. */
class ClassicTriangle(
    val picture: (hue: Float, side: UInt) -> ByteArray = ::trianglePicture,
    val sv: (x: Float, y: Float) -> List<Float> = ::triangleSv,
    val point: (s: Float, v: Float) -> List<Float> = ::trianglePoint,
)

/**
 * Classic's square as the plugins on have it: a picker plugin's ([Plugins.pickerOn]), its picture drawn by [drawPicker]
 * (on the open canvas's GPU), its touches, knobs and hue ring its own; else the [triangle] a plugin asks for
 * ([Plugins.colourTriangle]); none while neither (the app's own square), nor while a plugin fails to say. An answer a
 * plugin fails to give is none: the knob then sits as on the app's own square, and the touch picks nothing.
 */
fun classicSquare(p: Plugins, drawPicker: (hue: Float, side: UInt) -> ByteArray?, triangle: ClassicTriangle = ClassicTriangle()): ClassicSquare? = when {
    runCatching { p.pickerOn() }.getOrDefault(false) -> ClassicSquare(
        picture = { h, n -> runCatching { drawPicker(h, n.toUInt()) }.getOrNull() },
        pick = { x, y -> runCatching { p.pickerPick(x, y) }.getOrNull() },
        point = { s, v -> runCatching { p.pickerPoint(s, v) }.getOrNull() },
        hue = { x, y -> runCatching { p.pickerHue(x, y) }.getOrNull() },
        huePoint = { h -> runCatching { p.pickerHuePoint(h) }.getOrNull() },
    )
    runCatching { p.colourTriangle() }.getOrDefault(false) -> ClassicSquare(
        picture = { h, n -> runCatching { triangle.picture(h, n.toUInt()) }.getOrNull() },
        pick = { x, y -> runCatching { triangle.sv(x, y) }.getOrNull() },
        point = { s, v -> runCatching { triangle.point(s, v) }.getOrNull() },
    )
    else -> null
}

/** Where the knob of saturation [s] and brightness [v] sits in Classic's square (0..1 across and down): as [square] says, or as on the app's own. */
fun classicKnob(square: ClassicSquare?, s: Float, v: Float): List<Float> = square?.point?.invoke(s, v)?.takeIf { it.size >= 2 } ?: listOf(s, 1f - v)

/**
 * The hue, saturation and brightness a touch at ([x], [y]) of Classic's square picks (0..1 across and down) from the colour
 * [h], [s], [v]: on the app's own square saturation across and brightness up; on [square], what it says; on its hue ring
 * ([ring]: the touch began there), the hue alone. None while the plugin says nothing.
 */
fun classicTouch(square: ClassicSquare?, x: Float, y: Float, ring: Boolean, h: Float, s: Float, v: Float): List<Float>? {
    val (cx, cy) = x.coerceIn(0f, 1f) to y.coerceIn(0f, 1f)
    if (square == null) return listOf(h, cx, 1f - cy)
    if (ring) return square.hue(x, y)?.let { listOf(it, s, v) }
    return square.pick(cx, cy)?.takeIf { it.size >= 2 }?.let { listOf(h, it[0], it[1]) }
}

/** Whether a touch starting at ([x], [y]) of Classic's square is on [square]'s own hue ring. */
fun classicRing(square: ClassicSquare?, x: Float, y: Float): Boolean = square?.hue?.invoke(x, y) != null

/** The choices plugins' menus offer at Classic's corner: none while none has a menu there, or one fails to say. */
fun classicMenuChoices(p: Plugins): List<PluginChoice> = runCatching { p.menuChoices(PluginMenuPlace.CLASSIC) }.getOrDefault(emptyList())

/**
 * Classic's menu's rows: each choice by its label beside its icon ([icon]: none where its path can't be
 * read), the ones that stand now in the accent; a tap [choose]s it.
 */
fun classicMenuItems(
    choices: List<PluginChoice>,
    icon: (String) -> androidx.compose.ui.graphics.vector.ImageVector? = { d -> runCatching { io.github.artcraftandroid.procraft.ui.pluginChoiceIcon(d) }.getOrNull() },
    choose: (String) -> Unit,
): List<MenuItem> = choices.map { ch -> MenuItem(ch.label, icon(ch.icon), chosen = ch.chosen) { choose(ch.key) } }

/** The button for plugins' menus at Classic's corner: three white dots on a dark disc 26 across, its touch 36 across, 8 in. */
object ClassicMenuSize {
    val Touch = 36.dp
    val Disc = 26.dp
    val Dot = 1.6.dp
    val DotPitch = 5.5.dp
    val Inset = 8.dp
    val Fill = Color.Black.copy(alpha = 0.45f)
}

/** A row plugins add to a frame's options: In-between (a frame drawn between it and the next), or an action of theirs for the frame. */
sealed interface FramePluginRow {
    val label: String

    data object Inbetween : FramePluginRow {
        override val label: String get() = tr("In-between")
    }

    data class Action(val key: String, override val label: String) : FramePluginRow
}

/**
 * What plugins add under a frame's Duplicate and Delete: In-between while one draws in-betweens and another frame follows
 * ([beforeLast]), then their actions for a frame; none while a plugin fails to say.
 */
fun framePluginRows(p: Plugins, beforeLast: Boolean): List<FramePluginRow> =
    listOfNotNull(FramePluginRow.Inbetween.takeIf { beforeLast && runCatching { p.tweens() }.getOrDefault(false) }) +
        runCatching { p.actionsIn(PluginPlace.FRAME) }.getOrDefault(emptyList()).map { FramePluginRow.Action(it.key, it.label) }

/** The frame options card's height with [rows] more under Duplicate and Delete, each a line and a row. */
fun frameOptionsHeight(rows: Int): Dp = AssistSize.SheetHeight + (GuideSize.Line + AssistSize.SwitchRow) * rows

/**
 * What Adjustments shows for a filter layer's settings once the core opened them, as the core says
 * [adjustment] is open: its filter's card under the plugin's name for it ([pluginName]), or Curves or
 * Gradient Map for a filter they edit; none while nothing opened.
 */
fun filterLayerOpened(adjustment: io.github.artcraftandroid.procraft.core.Adjustment?, pluginName: String?): Pair<io.github.artcraftandroid.procraft.core.Adjustment, String>? = when (adjustment) {
    null -> null
    io.github.artcraftandroid.procraft.core.Adjustment.PLUGIN -> io.github.artcraftandroid.procraft.core.Adjustment.PLUGIN to (pluginName ?: tr("Filter Layer"))
    else -> ADJUSTMENT_GROUPS.flatten().firstOrNull { it.first == adjustment }
}

/** The filter layers on offer, a section for each of their groups. */
fun filterLayerSections(p: Plugins): List<List<Pair<String, String>>> =
    runCatching { p.layerFilters() }.getOrDefault(emptyList()).groupBy { it.group }.values.map { g -> g.map { it.id to it.label } }

/** A row of the plugins' group in Adjustments:a filter, by its plugin's id, or an action shown there, by its key. */
sealed interface AdjustPluginRow {
    val label: String

    data class Filter(val id: String, override val label: String) : AdjustPluginRow

    data class Action(val key: String, override val label: String) : AdjustPluginRow
}

/** The group Adjustments shows under its own four while plugins offer any: their filters, then their actions there. */
fun adjustPluginRows(p: Plugins): List<AdjustPluginRow> =
    runCatching { p.filters() }.getOrDefault(emptyList()).map { AdjustPluginRow.Filter(it.id, it.name) } +
        runCatching { p.actionsIn(PluginPlace.ADJUSTMENTS) }.getOrDefault(emptyList()).map { AdjustPluginRow.Action(it.key, it.label) }

/** Where a plugin slider's [value] sits along its track, 0..1. */
fun sliderFraction(least: Float, most: Float, value: Float): Float = if (most > least) ((value - least) / (most - least)).coerceIn(0f, 1f) else 0f

/** A plugin slider's value at [fraction] along its track, on its steps. */
fun sliderValueAt(least: Float, most: Float, step: Float, fraction: Float): Float {
    val v = least + (most - least) * fraction.coerceIn(0f, 1f)
    return if (step > 0f) (least + Math.round((v - least) / step) * step).coerceIn(least, most) else v
}

internal fun sliderText(value: Float, step: Float): String = if (step >= 1f) Math.round(value).toString() else String.format(java.util.Locale.ROOT, "%.2f", value)

/** Asks before Restricted mode goes off: plugins from outside the app then run. */
private fun askRestrictedOff(vm: PocketViewModel) {
    val warning = runCatching { vm.plugins.plugins.fullAccessWarning() }.getOrDefault(tr("Plugins from outside the app will run."))
    vm.alert = AlertShown(tr("Turn off Restricted mode?"), warning, tr("Turn off")) { vm.plugins.changeRestricted(false, sure = true) }
}

/** Asks before a plugin is removed, with its folder and its settings; the plugin store forgets where it came from. */
fun askRemovePlugin(vm: PocketViewModel, info: PluginInfo) {
    vm.alert = AlertShown(tr("Remove {0}?", info.name), tr("Its settings go with it."), tr("Remove")) {
        val said = vm.plugins.remove(info)
        if (said != null) vm.tell(said) else vm.pluginBrowse.removed(info.id)
    }
}

/**
 * Actions › Plugins, the tab's list in the Actions sheet: Import (the system's picker), Restricted
 * mode, then each plugin's card: its name, its words, how much of it this interface has, why it
 * does nothing, then its foot ([PluginCardFoot]) and, unfolded, its settings and its actions
 * (faint until it is on).
 */
@Composable
fun PluginsList(vm: PocketViewModel) {
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri -> uri?.let { vm.offerPlugin(it) } }
    androidx.compose.runtime.LaunchedEffect(Unit) { vm.pluginBrowse.countUpdates() }
    // the search over the installed plugins: each word in a name or a description
    var search by remember { mutableStateOf("") }
    val searching = search.isNotBlank()
    val folds = remember { PluginFolds() }
    val matching = { info: PluginInfo -> io.github.artcraftandroid.procraft.core.pluginMatches(info.name, info.description, search) }
    Column(Modifier.fillMaxWidth()) {
        val accent = LocalPocketColors.current.accent
        RowGroup {
            GroupRow(tr("Import"), onClick = { runCatching { picker.launch(arrayOf("*/*")) } }) {}
            // the plugin store: its list, each plugin's page, Install from URL, and updates
            GroupRow(tr("Browse plugins"), onClick = { vm.pluginBrowse.openWindow() }) {
                browseRowEnd(vm.pluginBrowse.updates)?.let { Text(it, color = accent, fontSize = 15.sp, maxLines = 1) }
            }
            GroupRow(if (vm.pluginBrowse.reading) tr("Checking…") else tr("Check for updates"), enabled = !vm.pluginBrowse.reading, onClick = { vm.pluginBrowse.checkUpdates() }) {}
            // (not while Restricted mode is on: the plugins from outside don't run then)
            if (updateAllShows(vm.pluginBrowse.updateList.size, vm.plugins.restricted)) {
                val busy = vm.pluginBrowse.updatingAll || vm.pluginBrowse.fetching
                GroupRow(if (vm.pluginBrowse.updatingAll) tr("Updating…") else tr("Update all"), enabled = !busy, onClick = { vm.pluginBrowse.updateAll() }) {}
            }
            GroupRow(tr("Restricted mode")) {
                PocketSwitch(vm.plugins.restricted) { on -> if (on) vm.plugins.changeRestricted(true) else askRestrictedOff(vm) }
            }
            Text(
                if (vm.plugins.restricted) tr("Community plugins are off. Turn off Restricted mode to use them.") else tr("Turn on Restricted mode to use the app without community plugins."),
                Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp), color = LocalPocketColors.current.secondaryText, fontSize = 13.sp,
            )
        }
        if (pluginSearchShows(vm.plugins.list.size, search)) RowGroup { FieldRow(search, tr("Search installed plugins"), { search = it }) }
        for (info in vm.plugins.list.filter(matching)) PluginCard(vm, info, folds)
    }
}

@Composable
private fun PluginCard(vm: PocketViewModel, info: PluginInfo, folds: PluginFolds) {
    val c = LocalPocketColors.current
    RowGroup {
        GroupRow(info.name)
        val words = pluginCardLines(
            info.description,
            io.github.artcraftandroid.procraft.core.pluginByline(info.version, info.publisher),
            io.github.artcraftandroid.procraft.canvas.reachWords(vm.plugins.reach(info), io.github.artcraftandroid.procraft.core.PluginInterface.POCKET),
            info.problem,
            vm.pluginBrowse.notes[info.id],
        )
        for (w in words) Text(w, Modifier.padding(horizontal = 16.dp).padding(bottom = 8.dp), color = c.secondaryText, fontSize = 13.sp)
        // an update is known (not while Restricted mode is on)
        if (updateRowShows(vm.pluginBrowse.updateList.map { it.id }, info.id, vm.plugins.restricted)) {
            GroupRow(if (vm.pluginBrowse.fetching) tr("Downloading…") else tr("Update"), enabled = !vm.pluginBrowse.fetching && !vm.pluginBrowse.updatingAll, onClick = { vm.pluginBrowse.update(info.id) }) {}
        }
        PluginCardFoot(info, folds, onSwitch = { vm.plugins.setOn(info, it) }, onRemove = { askRemovePlugin(vm, info) })
        Folding(folds.shows(info), info) { shown ->
            for (control in cardControls(shown)) ControlRow(vm, control)
            for (a in cardActions(shown)) {
                GroupRow(a.label, enabled = pluginActs(shown), onClick = { vm.runPluginAction(a.key) }) {}
            }
        }
    }
}

/**
 * A plugin card's foot: a trash button that removes it ([onRemove], which asks), its switch ([onSwitch]) and a gear that
 * unfolds its settings under them ([folds]). The switch opens them as it turns the plugin on and closes them as it turns it
 * off; the gear works either way.
 */
@Composable
internal fun PluginCardFoot(info: PluginInfo, folds: PluginFolds, onSwitch: (Boolean) -> Unit, onRemove: () -> Unit) {
    Row(Modifier.fillMaxWidth().padding(start = FootStart, end = FootEnd, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        // one of the app's own parts can't go
        if (info.source == PluginSource.FILE) FootButton(PcIcons.CardTrash, tr("Remove"), onClick = onRemove)
        Spacer(Modifier.weight(1f))
        // (kept off by Restricted mode, which its card says, it can't be flipped)
        Box(Modifier.padding(horizontal = 6.dp)) {
            PocketSwitch(info.on, enabled = !info.heldBack, label = info.name) { on ->
                folds.switched(info, on)
                onSwitch(on)
            }
        }
        // (its place kept where a plugin has none, so the cards' switches stand in line)
        if (pluginHasSettings(info)) FootButton(PcIcons.Gear, tr("Settings"), chosen = folds.shows(info)) { folds.flip(info) }
        else Spacer(Modifier.size(44.dp))
    }
}

/** A button at a card's foot, 44 across: [icon] in the accent while what it opens is [chosen] (null: it opens nothing). */
@Composable
private fun FootButton(icon: ImageVector, label: String, chosen: Boolean? = null, onClick: () -> Unit) {
    val c = LocalPocketColors.current
    Box(
        Modifier.size(44.dp).semantics {
            // said as open or closed by a screen reader
            if (chosen == true) collapse { onClick(); true }
            if (chosen == false) expand { onClick(); true }
        }.clickable(role = Role.Button, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = label, tint = if (chosen == true) c.accent else c.rowText, modifier = Modifier.size(24.dp))
    }
}

@Composable
private fun ControlRow(vm: PocketViewModel, control: PluginControl) {
    when (control) {
        is PluginControl.Switch -> GroupRow(control.control.label) { PocketSwitch(control.control.on) { on -> vm.plugins.setSwitch(control.control.key, on) } }
        is PluginControl.Slider -> PluginSliderRow(control.control) { vm.plugins.setSlider(control.control, it) }
        is PluginControl.File -> PluginFileRow(vm, control.control)
        is PluginControl.Folder -> PluginFolderRow(vm, control.control)
        is PluginControl.Texture -> PluginTextureRow(vm, control.control)
        is PluginControl.Colour -> PluginColourRow(vm, control.control)
    }
}

/** The rows of plugin [info]'s card, on or off: one made of features has what comes under none of them, then each feature's switch and, while that is on, what comes under it; any other its own. */
fun cardControls(info: PluginInfo): List<PluginControl> =
    if (info.features.isEmpty()) info.controls
    else info.top + info.features.flatMap { f -> listOf(PluginControl.Switch(f.control)) + if (f.control.on) f.controls else emptyList() }

/** The actions at the foot of plugin [info]'s card, on or off (they run only while it is on): its own, or those of its features that are on. */
fun cardActions(info: PluginInfo): List<PluginAction> =
    (if (info.features.isEmpty()) info.actions else info.features.filter { it.control.on }.flatMap { it.actions }).filter { it.place == PluginPlace.CARD }

/** Every control of the plugins [list]: their cards' tops, their own and their features'. */
fun allPluginControls(list: List<PluginInfo>): List<PluginControl> = list.flatMap { p -> p.top + p.controls + p.features.flatMap { it.controls } }

/** The plugins' texture control [key], as it is now (a picture added or deleted changes what it offers); none if no plugin has it. */
fun pluginTexture(list: List<PluginInfo>, key: String): PluginTexture? =
    allPluginControls(list).filterIsInstance<PluginControl.Texture>().firstOrNull { it.control.key == key }?.control

/** What the picture picked for a plugin's file control [key] is called; none while none is. */
fun pluginPictureName(list: List<PluginInfo>, key: String): String? =
    allPluginControls(list).filterIsInstance<PluginControl.File>().firstOrNull { it.control.key == key }?.control?.chosen

/**
 * What texture control [control] has chosen, in words: a grain's name of the app's [grains] (nothing while they are
 * still being read), the name of one of the plugin's own pictures ([pictureName]), or None.
 */
fun textureName(control: PluginTexture, grains: List<String>, pictureName: (String) -> String?): String {
    val v = control.value
    if (v > 0 && grains.isEmpty()) return ""
    val named = when {
        v > 0 -> grains.getOrNull(v)
        v < 0 -> control.own.getOrNull(-1 - v)?.let(pictureName)
        else -> null
    }
    return named ?: tr("None")
}

/** A tile of the Textures sheet: its name, the value it sets (none: the tile that adds a picture), and the plugin's file control its picture is kept by. */
data class TextureTile(val name: String, val value: Int?, val file: String?)

/**
 * The Textures sheet's tiles for texture control [control]: the app's [grains] (the first, Blank, for none), then the
 * pictures picked for the plugin's own file controls it offers ([pictureName]; those with none passed over), then,
 * while one of them has none, the tile that adds a picture.
 */
fun textureTiles(control: PluginTexture, grains: List<String>, pictureName: (String) -> String?): List<TextureTile> = buildList {
    grains.forEachIndexed { n, name -> add(TextureTile(name, n, null)) }
    control.own.forEachIndexed { at, file -> pictureName(file)?.let { add(TextureTile(it, -1 - at, file)) } }
    if (textureFreeFile(control, pictureName) != null) add(TextureTile(tr("Add a picture"), null, null))
}

/** Where a picture added for [control] goes: the first of its own file controls with none picked, and the value that chooses it; none while all have one. */
fun textureFreeFile(control: PluginTexture, pictureName: (String) -> String?): Pair<String, Int>? =
    control.own.indexOfFirst { pictureName(it) == null }.takeIf { it >= 0 }?.let { at -> control.own[at] to -1 - at }

/** A plugin's picture (RGBA rows, not premultiplied) as Compose shows one; none if its size and pixels don't agree. */
fun pluginPictureBitmap(p: PluginPicture): ImageBitmap? {
    val (w, h) = p.width.toInt() to p.height.toInt()
    if (w <= 0 || h <= 0 || p.pixels.size != w * h * 4) return null
    val argb = IntArray(w * h) { i ->
        val o = i * 4
        val c = { k: Int -> p.pixels[o + k].toInt() and 0xFF }
        (c(3) shl 24) or (c(0) shl 16) or (c(1) shl 8) or c(2)
    }
    return android.graphics.Bitmap.createBitmap(argb, w, h, android.graphics.Bitmap.Config.ARGB_8888).asImageBitmap()
}

/** A plugin's texture control, on its card and its panels: its label, the texture chosen in the accent at its end; a tap opens the Textures sheet. */
@Composable
private fun PluginTextureRow(vm: PocketViewModel, texture: PluginTexture) {
    val c = LocalPocketColors.current
    LaunchedEffect(Unit) { vm.readTextureGrains() }
    val name = textureName(texture, vm.textureGrains.map { it.first }) { pluginPictureName(vm.plugins.list, it) }
    GroupRow(texture.label, onClick = { vm.texturesFor = texture.key }) {
        Text(name, Modifier.padding(start = 12.dp), color = c.accent, fontSize = 17.sp, maxLines = 1)
    }
}

/** The Textures sheet's tiles: three to a line, 12 apart, each a square picture over its name. */
object TextureSheetSize {
    const val PerLine = 3
    val Gap = 12.dp
    val Corner = 9.dp
    val ChosenEdge = 3.dp
    val Edge = 1.dp
}

/**
 * The Textures sheet texture control [key] opens: the app's grains, then the pictures picked for the plugin's own picture
 * controls it offers, then a tile that picks another into the first of them with none (and chooses it). A tap chooses
 * one and closes it; holding one of the plugin's pictures asks to delete it. It goes with the control.
 */
@Composable
fun TexturesSheet(vm: PocketViewModel, key: String) {
    val c = LocalPocketColors.current
    val control = pluginTexture(vm.plugins.list, key)
    LaunchedEffect(Unit) { vm.readTextureGrains() }
    LaunchedEffect(control == null) { if (control == null) vm.texturesFor = null }
    InnerBack(true, vm) { vm.texturesFor = null }
    if (control == null) return
    val pictureName = { file: String -> pluginPictureName(vm.plugins.list, file) }
    val grains = vm.textureGrains
    val tiles = textureTiles(control, grains.map { it.first }, pictureName)
    val free = textureFreeFile(control, pictureName)
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null && free != null) {
            vm.pickPluginTexture(control.key, free.first, free.second, uri)
            vm.texturesFor = null
        }
    }
    PocketSheet(Detent.Full, {}, { vm.texturesFor = null }, detents = listOf(Detent.Full)) {
        SheetHeader(tr("Textures"))
        LazyVerticalGrid(
            GridCells.Fixed(TextureSheetSize.PerLine), Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = 24.dp),
            horizontalArrangement = Arrangement.spacedBy(TextureSheetSize.Gap), verticalArrangement = Arrangement.spacedBy(TextureSheetSize.Gap),
        ) {
            items(tiles.size) { k ->
                val tile = tiles[k]
                val chosen = tile.value != null && tile.value == control.value
                val own by produceState<ImageBitmap?>(null, tile.file, tile.name) {
                    value = tile.file?.let { f -> withContext(Dispatchers.IO) { vm.plugins.pictureThumbnail(f)?.let(::pluginPictureBitmap) } }
                }
                val image = tile.value?.takeIf { it >= 0 }?.let { grains.getOrNull(it)?.second } ?: own
                Column(
                    Modifier.pointerInput(tile) {
                        detectTapGestures(
                            onTap = {
                                when (val value = tile.value) {
                                    null -> runCatching { picker.launch(arrayOf("image/*")) }
                                    else -> {
                                        vm.plugins.setTexture(control.key, value)
                                        vm.texturesFor = null
                                    }
                                }
                            },
                            onLongPress = {
                                val file = tile.file ?: return@detectTapGestures
                                vm.alert = deleteAlert(tr("Delete this picture?"), tr("It goes from the plugin's textures.")) { vm.plugins.clearFile(file) }
                            },
                        )
                    },
                ) {
                    val shape = SmoothCornerShape(TextureSheetSize.Corner)
                    Box(
                        Modifier.fillMaxWidth().aspectRatio(1f).clip(shape).background(Color.Black)
                            .border(if (chosen) TextureSheetSize.ChosenEdge else TextureSheetSize.Edge, if (chosen) c.accent else c.secondaryText, shape),
                        contentAlignment = Alignment.Center,
                    ) {
                        when {
                            image != null -> Image(image, tile.name, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
                            tile.value == null -> Text("+", color = c.accent, fontSize = 40.sp) // i18n: literal
                        }
                    }
                    Text(tile.name, Modifier.padding(start = 3.dp, top = 5.dp), color = c.rowText, fontSize = 13.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                }
            }
        }
    }
}

/** What a file or folder control's row shows at its end: the name of what is picked, and what a tap there does (Clear), or what a tap on the row does (Import, Choose). */
fun pickedRowEnd(chosen: String?, folder: Boolean): Pair<String?, String> =
    if (chosen != null) chosen to tr("Clear") else null to if (folder) tr("Choose") else tr("Import")

/** The files a file control's picker offers: pictures, or sounds. */
fun pickedFileTypes(file: io.github.artcraftandroid.procraft.core.PluginFile): Array<String> =
    arrayOf(if (file.accepts == io.github.artcraftandroid.procraft.core.PluginFileKind.PICTURE) "image/*" else "audio/*")

/** A picture or a sound picked for a plugin: its label, then Import, or the file's name and Clear; a tap opens the system's picker. */
@Composable
private fun PluginFileRow(vm: PocketViewModel, file: io.github.artcraftandroid.procraft.core.PluginFile) {
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri -> uri?.let { vm.pickPluginFile(file, it) } }
    PickedRow(file.label, file.chosen, folder = false, onPick = { runCatching { picker.launch(pickedFileTypes(file)) } }) { vm.plugins.clearFile(file.key) }
}

/** A folder picked for a plugin: its label, then Choose, or the folder's name and Clear; a tap opens the system's folder picker. */
@Composable
private fun PluginFolderRow(vm: PocketViewModel, folder: io.github.artcraftandroid.procraft.core.PluginFolder) {
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree -> tree?.let { vm.pickPluginFolder(folder.key, it) } }
    PickedRow(folder.label, folder.chosen, folder = true, onPick = { runCatching { picker.launch(null) } }) { vm.plugins.clearFile(folder.key) }
}

@Composable
private fun PickedRow(label: String, chosen: String?, folder: Boolean, onPick: () -> Unit, onClear: () -> Unit) {
    val c = LocalPocketColors.current
    val (name, act) = pickedRowEnd(chosen, folder)
    GroupRow(label, onClick = onPick) {
        if (name != null) Text(name, Modifier.padding(start = 12.dp).weight(1f, fill = false), color = c.secondaryText, fontSize = 15.sp, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
        Text(act, Modifier.padding(start = 12.dp).then(if (name != null) Modifier.clickable(onClick = onClear) else Modifier), color = c.accent, fontSize = 17.sp, maxLines = 1)
    }
}

@Composable
private fun PluginSliderRow(s: PluginSlider, set: (Float) -> Unit) {
    Box(Modifier.padding(horizontal = 16.dp, vertical = 3.dp)) {
        SliderRow(s.label, sliderFraction(s.least, s.most, s.value), text = sliderText(s.value, s.step), width = Dp.Unspecified, onReset = { s.resetsTo?.let(set) }) { f ->
            set(sliderValueAt(s.least, s.most, s.step, f))
        }
    }
}

/** The heights a plugin's panel has: while pictures are arranged on the canvas over it ([arranging]), half the screen at most, and low at its foot. */
internal fun pluginPanelDetents(arranging: Boolean): List<Detent> = if (arranging) listOf(Detent.Small, Detent.Half) else listOf(Detent.Half, Detent.Full)

/** The panel a plugin's action shows, as a sheet: its title and its rows, each touch told to the plugin; dragged away, it closes. */
@Composable
fun PluginPanelSheet(vm: PocketViewModel, panel: PluginPanel) {
    val c = LocalPocketColors.current
    // (asked off the main thread, which never waits on the canvas)
    val arranging by produceState(false, panel) {
        value = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.Default) { runCatching { vm.session?.arrangingPictures() }.getOrNull() == true }
    }
    var detent by remember { mutableStateOf(Detent.Half) }
    PocketSheet(detent, { detent = it }, { vm.plugins.closePanel() }, detents = pluginPanelDetents(arranging)) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
            Text(panel.title, Modifier.padding(horizontal = 20.dp, vertical = 8.dp), color = c.title, fontSize = 17.sp, fontWeight = FontWeight.Bold)
            RowGroup {
                panel.rows.forEachIndexed { i, row ->
                    when (row) {
                        is PanelRow.Text -> Text(row.text, Modifier.padding(16.dp), color = c.secondaryText, fontSize = 15.sp)
                        is PanelRow.Slider -> Box(Modifier.padding(horizontal = 16.dp, vertical = 3.dp)) {
                            SliderRow(row.label, sliderFraction(row.least, row.most, row.value), text = sliderText(row.value, row.step) + row.unit, width = Dp.Unspecified) { f ->
                                vm.touchPluginPanel(i, sliderValueAt(row.least, row.most, row.step, f))
                            }
                        }
                        is PanelRow.Switch -> GroupRow(row.label) { PocketSwitch(row.on) { on -> vm.touchPluginPanel(i, if (on) 1f else 0f) } }
                        is PanelRow.Choice -> GroupRow(row.label, onClick = { vm.touchPluginPanel(i, nextChoice(row.chosen.toInt(), row.options.size).toFloat()) }) {
                            Text(row.options.getOrElse(row.chosen.toInt()) { "" }, color = c.accent, fontSize = 17.sp)
                        }
                        is PanelRow.Button -> GroupRow(row.label, onClick = { vm.touchPluginPanel(i, 1f) }) {}
                        is PanelRow.Buttons -> io.github.artcraftandroid.procraft.ui.PanelButtonsRow(row.label, row.buttons, c.rowText, c.sheet, c.accent) { vm.touchPluginPanel(i, it.toFloat()) }
                        is PanelRow.Colours -> PanelColoursRow(row) { vm.touchPluginPanel(i, it.toFloat()) }
                        is PanelRow.Brushes -> PanelBrushesRow(vm, row) { vm.touchPluginPanel(i, it.toFloat()) }
                        is PanelRow.Keys -> PanelKeysRow(row) { vm.touchPluginPanel(i, 1f) }
                        // one of its texture controls, as its card shows it (others show nothing)
                        is PanelRow.Control -> pluginTexture(vm.plugins.list, row.key)?.let { PluginTextureRow(vm, it) }
                    }
                }
            }
            GroupRow(tr("Done"), onClick = { vm.plugins.closePanel() }) {}
        }
    }
}

/** A colour or a brush on a ring panel: its row and its place in it, its middle (from the screen's top left) and its size. */
data class RingSpot(val row: Int, val index: Int, val x: Dp, val y: Dp, val size: Dp)

/** A ring panel laid out on the screen: its middle, how far its backdrop reaches, how much it was made smaller, and its spots. */
data class RingLayout(val middle: DpOffset, val reach: Dp, val scale: Float, val spots: List<RingSpot>)

/**
 * A ring panel of [rows] on a screen [width] × [height] (dp), laid out as the Full interface lays it out round [at] (the
 * screen's middle when none: Pocket has no pen buttons), all of it made smaller alike where the screen is narrower than
 * it, so the outer ring stays on the screen.
 */
fun pocketRing(rows: List<PanelRow>, at: DpOffset?, width: Dp, height: Dp): RingLayout {
    val whole = ringReach(rows)
    val scale = minOf(1f, minOf(width.value, height.value) / (2f * whole.value))
    val reach = whole * scale
    val middle = ringMiddle(at ?: DpOffset(width / 2, height / 2), reach, width, height)
    val spots = rows.withIndex().flatMap { (r, row) ->
        val (n, base) = when (row) {
            is PanelRow.Colours -> row.colours.size to RingColour
            is PanelRow.Brushes -> row.brushes.size to RingBrush
            // a ring holds no other kind of row
            else -> 0 to 0.dp
        }
        val radius = ringRadius(r)
        val size = ringItem(base, radius, n) * scale
        (0 until n).map { i -> ringPlace(i, n, radius * scale).let { p -> RingSpot(r, i, middle.x + p.x, middle.y + p.y, size) } }
    }
    return RingLayout(middle, reach, scale, spots)
}

/**
 * A plugin's panel that asks to be a ring (interface 11), as the Full interface shows it where the pen was: round the
 * screen's middle, its rows of colours and brushes each a ring about it, the first innermost, on a round backdrop, made
 * smaller where the phone is too narrow for it ([pocketRing]). A colour or a brush tapped is told to the plugin as its
 * place; a tap anywhere else closes it, as Done would.
 */
@Composable
fun PluginRingPanel(vm: PocketViewModel, panel: PluginPanel) {
    val c = LocalPocketColors.current
    val density = LocalDensity.current
    BoxWithConstraints(
        Modifier.fillMaxSize().pointerInput(panel) {
            awaitEachGesture {
                awaitFirstDown().consume()
                vm.plugins.closePanel()
            }
        },
    ) {
        val at = panel.at?.let { with(density) { DpOffset(it.x.toDp(), it.y.toDp()) } }
        val ring = pocketRing(panel.rows, at, maxWidth, maxHeight)
        val mx = ring.middle.x
        val my = ring.middle.y
        // the backdrop, which takes its own taps (between the items) without closing
        Box(
            Modifier.offset(mx - ring.reach, my - ring.reach).size(ring.reach * 2).clip(CircleShape).background(c.popup)
                .semantics { contentDescription = panel.title }
                .pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } },
        )
        // its middle
        Box(Modifier.offset(mx - 4.dp, my - 4.dp).size(8.dp).border(1.5.dp, c.glyphDim, CircleShape))
        for (spot in ring.spots) {
            val place = Modifier.offset(spot.x - spot.size / 2, spot.y - spot.size / 2)
            val tap = { vm.touchPluginPanel(spot.row, spot.index.toFloat()) }
            when (val row = panel.rows.getOrNull(spot.row)) {
                is PanelRow.Colours -> panelDiscs(row).getOrNull(spot.index)?.let { disc ->
                    Box(
                        place.size(spot.size).clip(CircleShape).clickable(onClick = tap)
                            .then(if (disc.chosen) Modifier.border(PanelDiscSize.Ring, c.rowText, CircleShape).padding(PanelDiscSize.RingGap) else Modifier)
                            .clip(CircleShape).background(disc.colour),
                    )
                }
                is PanelRow.Brushes -> row.brushes.getOrNull(spot.index)?.let { b -> PanelBrushDisc(vm, b, row.chosen?.toInt() == spot.index, place, spot.size, tap) }
                else -> {}
            }
        }
    }
}

/**
 * A panel a plugin draws itself, as a sheet: its title, its picture (as wide as the sheet allows, the plugin told the
 * size it is laid out at), its touches told to the plugin, and Done; dragged away, it closes.
 */
@Composable
fun DrawnPanelSheet(vm: PocketViewModel, panel: io.github.artcraftandroid.procraft.core.DrawnPanel) {
    val c = LocalPocketColors.current
    PocketSheet(Detent.Half, {}, { vm.plugins.closePanel() }, detents = listOf(Detent.Half, Detent.Full)) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState())) {
            if (panel.title.isNotEmpty()) Text(panel.title, Modifier.padding(horizontal = 20.dp, vertical = 8.dp), color = c.title, fontSize = 17.sp, fontWeight = FontWeight.Bold)
            BoxWithConstraints(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp), contentAlignment = Alignment.TopCenter) {
                val room = maxWidth.value
                io.github.artcraftandroid.procraft.ui.DrawnPicture(
                    panel, { asset -> vm.plugins.drawnImage(panel.plugin, asset) }, vm.plugins::sizeDrawn, vm.plugins::touchDrawn,
                    width = pluginPanelWidth(panel.width, room).dp,
                )
            }
            GroupRow(tr("Done"), onClick = { vm.plugins.closePanel() }) {}
        }
    }
}

/**
 * A panel of a plugin's own page, as a sheet: its title, the page in a WebView (as wide and tall as the sheet allows,
 * the page scrolling itself), and Done; dragged away, it closes.
 */
@Composable
fun WebPanelSheet(vm: PocketViewModel, panel: io.github.artcraftandroid.procraft.core.WebPanel) {
    val c = LocalPocketColors.current
    PocketSheet(Detent.Full, {}, { vm.plugins.closePanel() }, detents = listOf(Detent.Full)) {
        if (panel.title.isNotEmpty()) Text(panel.title, Modifier.padding(horizontal = 20.dp, vertical = 8.dp), color = c.title, fontSize = 17.sp, fontWeight = FontWeight.Bold)
        BoxWithConstraints(Modifier.fillMaxWidth().weight(1f).padding(horizontal = 16.dp, vertical = 4.dp), contentAlignment = Alignment.TopCenter) {
            val (wide, tall) = maxWidth.value to maxHeight.value
            io.github.artcraftandroid.procraft.ui.WebPanelPage(vm.plugins.webHost, panel, pluginPanelWidth(panel.width, wide).dp, pluginPanelWidth(panel.height, tall).dp)
        }
        GroupRow(tr("Done"), onClick = { vm.plugins.closePanel() }) {}
    }
}

/** The choice after [chosen] of [count], round to the first. */
fun nextChoice(chosen: Int, count: Int): Int = if (count <= 0) 0 else (chosen + 1) % count

/** A disc of a plugin panel's row of colours: its colour, made opaque, and whether it is the one chosen (ringed). */
data class PanelDisc(val colour: Color, val chosen: Boolean)

/** [row]'s colours as discs, in order, the one at its `chosen` ringed (none while it names none there). */
fun panelDiscs(row: PanelRow.Colours): List<PanelDisc> =
    row.colours.mapIndexed { at, colour -> PanelDisc(Color(0xFF000000L or (colour.toLong() and 0xFFFFFFL)), row.chosen?.toInt() == at) }

/** A plugin panel's discs: a colour 24 across in a box 30 across (the tap's), as the Full interface has them; a brush's sample 34 across, 4 apart. */
object PanelDiscSize {
    val Colour = 24.dp
    val ColourBox = 30.dp
    val Ring = 2.dp
    val RingGap = 4.dp
    val Brush = 34.dp
    val BrushGap = 4.dp
}

/**
 * How many discs [pitch] apart a line [room] wide holds: at least one. A phone's panel holds the
 * eight colours of a label on one line under their row's label; more go on to the next.
 */
fun discsPerLine(room: Dp, pitch: Dp): Int = if (pitch.value > 0f) (room.value / pitch.value).toInt().coerceAtLeast(1) else 1

/** A row of colours on a plugin's panel: its label, then the discs on lines of their own under it, the one chosen ringed; a tap picks one. */
@Composable
private fun PanelColoursRow(row: PanelRow.Colours, onPick: (Int) -> Unit) {
    val c = LocalPocketColors.current
    val discs = panelDiscs(row)
    Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 10.dp, top = 11.dp, bottom = 7.dp)) {
        Text(row.label, color = c.rowText, fontSize = 17.sp, maxLines = 1)
        BoxWithConstraints(Modifier.fillMaxWidth().padding(top = 4.dp)) {
            val perLine = discsPerLine(maxWidth, PanelDiscSize.ColourBox)
            Column {
                discs.withIndex().chunked(perLine).forEach { line ->
                    Row {
                        for ((at, disc) in line) {
                            Box(Modifier.size(PanelDiscSize.ColourBox).clip(CircleShape).clickable { onPick(at) }, contentAlignment = Alignment.Center) {
                                Box(
                                    Modifier.size(PanelDiscSize.Colour).clip(CircleShape)
                                        .then(if (disc.chosen) Modifier.border(PanelDiscSize.Ring, c.rowText, CircleShape).padding(PanelDiscSize.RingGap) else Modifier)
                                        .clip(CircleShape).background(disc.colour),
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

/** A row of brushes on a plugin's panel: its label, then each brush's sample stroke in a disc on lines under it, the one chosen on the accent; a tap picks one. */
@Composable
private fun PanelBrushesRow(vm: PocketViewModel, row: PanelRow.Brushes, onPick: (Int) -> Unit) {
    val c = LocalPocketColors.current
    Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 10.dp, top = 11.dp, bottom = 10.dp)) {
        Text(row.label, color = c.rowText, fontSize = 17.sp, maxLines = 1)
        BoxWithConstraints(Modifier.fillMaxWidth().padding(top = 8.dp)) {
            val perLine = discsPerLine(maxWidth + PanelDiscSize.BrushGap, PanelDiscSize.Brush + PanelDiscSize.BrushGap)
            Column(verticalArrangement = Arrangement.spacedBy(PanelDiscSize.BrushGap)) {
                row.brushes.withIndex().chunked(perLine).forEach { line ->
                    Row(horizontalArrangement = Arrangement.spacedBy(PanelDiscSize.BrushGap)) {
                        for ((at, b) in line) PanelBrushDisc(vm, b, row.chosen?.toInt() == at) { onPick(at) }
                    }
                }
            }
        }
    }
}

/** A brush's sample stroke in a disc [tall] across (the library's, cropped to the middle), on the accent while it is the one chosen. */
@Composable
private fun PanelBrushDisc(vm: PocketViewModel, b: PanelBrush, chosen: Boolean, modifier: Modifier = Modifier, tall: Dp = PanelDiscSize.Brush, onTap: () -> Unit) {
    val c = LocalPocketColors.current
    val density = LocalDensity.current.density
    val pixels = Pair((tall.value * BrushPreviewSize.Wide.value / BrushPreviewSize.Tall.value * density).roundToInt().toUInt(), (tall.value * density).roundToInt().toUInt())
    val session = vm.session
    val preview by produceState<ImageBitmap?>(null, session, b.set, b.index, pixels) {
        value = session?.let { s -> withContext(Dispatchers.IO) { runCatching { s.brushPreview(b.set, b.index, pixels.first, pixels.second)?.toImageBitmap() }.getOrNull() } }
    }
    Box(
        modifier.size(tall).clip(CircleShape).background(if (chosen) c.accent else c.roundButton).clickable(onClick = onTap).semantics { contentDescription = b.name },
        contentAlignment = Alignment.Center,
    ) {
        preview?.let { Image(it, null, Modifier.size(tall), contentScale = ContentScale.Crop, colorFilter = ColorFilter.tint(previewInk(c, chosen))) }
    }
}

/** A row of keys on a plugin's panel: its label, the keys at its end in grey; tapped as a button is. */
@Composable
private fun PanelKeysRow(row: PanelRow.Keys, onClick: () -> Unit) {
    val c = LocalPocketColors.current
    GroupRow(row.label, onClick = onClick) { Text(row.keys, Modifier.padding(start = 12.dp), color = c.secondaryText, fontSize = 15.sp, maxLines = 1) }
}
