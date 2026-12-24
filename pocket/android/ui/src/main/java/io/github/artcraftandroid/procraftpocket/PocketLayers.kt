package io.github.artcraftandroid.procraftpocket

import androidx.compose.runtime.DisposableEffect
import io.github.artcraftandroid.procraft.localized
import io.github.artcraftandroid.procraft.message
import io.github.artcraftandroid.procraft.tr
import android.content.Context
import android.os.SystemClock
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.viewModelScope
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.CanvasSessionInterface
import io.github.artcraftandroid.procraft.core.LayerInfo
import io.github.artcraftandroid.procraft.core.LayerOption
import io.github.artcraftandroid.procraft.core.LayerOptionRow
import io.github.artcraftandroid.procraft.core.LayerType
import io.github.artcraftandroid.procraft.core.PluginPlace
import io.github.artcraftandroid.procraft.core.ShownRow
import io.github.artcraftandroid.procraft.core.ThumbnailImage
import io.github.artcraftandroid.procraft.core.blendModes
import io.github.artcraftandroid.procraft.core.rowHoldSeconds
import io.github.artcraftandroid.procraft.ui.PcIcons
import io.github.artcraftandroid.procraft.ui.ThumbnailBadge
import io.github.artcraftandroid.procraft.ui.labelled
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** A layer's options, in the phone's order: what each does, by the core, and what follows it ([LayerOptionAfter]). */
val LAYER_OPTIONS: List<Pair<String, (CanvasSessionInterface, LayerInfo) -> LayerOptionAfter>> = listOf(
    message("Rename") to { _, _ -> LayerOptionAfter.Rename },
    message("Select") to changes { s, l -> s.selectLayerContents(l.id) },
    // what it copied is kept, for Copy & Paste's Paste
    message("Copy") to { s, _ -> LayerOptionAfter.Copied(s.copyLayer()) },
    message("Fill Layer") to changes { s, l -> s.fillLayer(l.id) },
    message("Clear") to changes { s, _ -> s.clearLayer() },
    message("Alpha Lock") to changes { s, l -> s.setLayerAlphaLock(l.id, !l.alphaLock) },
    message("Mask") to changes { s, l -> s.addMask(l.id) },
    message("Clipping Mask") to changes { s, l -> s.setLayerClipped(l.id, !l.clipped) },
    message("Invert") to changes { s, l -> s.invertLayer(l.id) },
    message("Reference") to changes { s, l -> s.setLayerReference(l.id, !l.reference) },
    message("Merge Down") to changes { s, l -> s.mergeDown(l.id) },
    message("Combine Down") to changes { s, l -> s.combineDown(l.id) },
)

/** An option that changes the canvas ([act]): what reads it reads again after. */
private fun changes(act: (CanvasSessionInterface, LayerInfo) -> Unit): (CanvasSessionInterface, LayerInfo) -> LayerOptionAfter = { s, l ->
    act(s, l)
    LayerOptionAfter.Changed
}

/** A text layer's options, in the phone's order (Edit Text and Rasterize are the app's to do). */
val TEXT_LAYER_OPTIONS = listOf(message("Rename"), message("Select"), message("Copy"), message("Mask"), message("Clipping Mask"), message("Edit Text"), message("Rasterize"), message("Reference"), message("Merge Down"), message("Combine Down"))

/**
 * A filter layer's options, in the phone's order: it has no paint to select, copy, fill, clear or
 * invert, and Filter Settings opens its filter's settings again (the app's to do).
 */
val FILTER_LAYER_OPTIONS = listOf(message("Rename"), message("Filter Settings"), message("Mask"), message("Clipping Mask"), message("Merge Down"), message("Combine Down"))

/** The options a layer's tap offers: a text layer's ([text]), a filter layer's ([filter]), else a layer's own. */
fun layerOptionNames(text: Boolean, filter: Boolean): List<String> = when {
    text -> TEXT_LAYER_OPTIONS
    filter -> FILTER_LAYER_OPTIONS
    else -> LAYER_OPTIONS.map { it.first }
}

/**
 * A plugin's layer's options: the core's rows for it ([rows], as `layerOptions` gives them), in its order and
 * labelled as it labels them, Reference as Pocket's other menus call it; a row that can't be chosen is left out.
 * Its pixels come from its strokes, so the core offers no Fill Layer, Alpha Lock or Invert, but Clear, Recolour,
 * Apply Brush and Rasterize; locked (its plugin off) only what leaves its strokes as they are.
 */
fun pluginLayerOptions(rows: List<LayerOptionRow>): List<Pair<LayerOption, String>> =
    rows.filter { it.enabled }.map { r -> r.option to if (r.option == LayerOption.REFERENCE) tr("Reference") else r.label }

/** What the sheet does once a layer's option has run on the canvas ([layerOptionCommand]). */
sealed interface LayerOptionAfter {
    /** The canvas changed: what reads it reads again. */
    data object Changed : LayerOptionAfter

    /** The layer's name is edited in its row. */
    data object Rename : LayerOptionAfter

    /** What was copied ([image], none if nothing was), kept to paste. */
    data class Copied(val image: ThumbnailImage?) : LayerOptionAfter

    /** Its text opens to edit. */
    data object EditText : LayerOptionAfter

    /** Its filter's settings open. */
    data object FilterSettings : LayerOptionAfter
}

/**
 * Runs the option [o] of layer [l] (the layer in use) on the canvas [s] by the core's commands, as the Full
 * interface's options do: Recolour gives the strokes the selection takes (every one with nothing selected) the paint
 * colour, Apply Brush the paint brush with its size and opacity.
 */
fun layerOptionCommand(o: LayerOption, s: CanvasSessionInterface, l: LayerInfo): LayerOptionAfter {
    when (o) {
        LayerOption.RENAME -> return LayerOptionAfter.Rename
        LayerOption.COPY -> return LayerOptionAfter.Copied(s.copyLayer())
        LayerOption.EDIT_TEXT -> return LayerOptionAfter.EditText
        LayerOption.FILTER_SETTINGS -> return LayerOptionAfter.FilterSettings
        LayerOption.UNGROUP -> s.ungroup(l.id)
        LayerOption.FLATTEN -> s.flattenGroup(l.id)
        LayerOption.SELECT -> s.selectLayerContents(l.id)
        LayerOption.FILL -> s.fillLayer(l.id)
        LayerOption.CLEAR -> {
            s.selectLayer(l.id)
            s.clearLayer()
        }
        LayerOption.ALPHA_LOCK -> s.setLayerAlphaLock(l.id, !l.alphaLock)
        LayerOption.MASK -> s.addMask(l.id)
        LayerOption.CLIPPING_MASK -> s.setLayerClipped(l.id, !l.clipped)
        LayerOption.DRAWING_ASSIST -> s.setGuideAssisted(!l.assisted)
        LayerOption.INVERT -> s.invertLayer(l.id)
        LayerOption.REFERENCE -> s.setLayerReference(l.id, !l.reference)
        LayerOption.RASTERIZE -> s.rasterizeLayer(l.id)
        LayerOption.RECOLOUR -> {
            s.selectLayer(l.id)
            s.restylePluginItems(true, false, false, false)
        }
        LayerOption.APPLY_BRUSH -> {
            s.selectLayer(l.id)
            s.restylePluginItems(false, true, true, true)
        }
        LayerOption.MERGE_DOWN -> s.mergeDown(l.id)
        LayerOption.COMBINE_DOWN -> s.combineDown(l.id)
        LayerOption.MERGE_MASK -> s.mergeMask(l.id)
    }
    return LayerOptionAfter.Changed
}

/** A blend mode's letter on a layer's row (Normal shows N). */
fun blendLetter(name: String): String = name.firstOrNull()?.uppercase() ?: "N"

/** The layer list's sizes, as measured on the phone (from a row's left, x 28 on the screen). */
object LayerListSize {
    /** A row swiped left: its content 246 to the left, Lock, Duplicate and Delete 78 wide, 81 apart, from 99. */
    val SwipeShift = 246.dp
    val SwipeButton = 78.dp
    val SwipePitch = 81.dp
    val SwipeFirstX = 99.dp
    val SwipeCorner = 12.dp

    /** How far a row is dragged across before it opens or closes (not measured). */
    val SwipeOpens = 40.dp

    /** A group's row: 42 tall open (a 4-pt bar 93 wide at 4 in place of the thumbnail), 79 closed (a miniature 93 × 70 at (4, 4)). */
    val GroupRow = 42.dp
    val ClosedGroupRow = 79.dp
    val GroupBarX = 4.dp
    val GroupBarWidth = 93.dp
    val GroupBar = 4.dp
    val MiniX = 4.dp
    val MiniTop = 4.dp
    val MiniWidth = 93.dp
    val MiniHeight = 70.dp
    val MiniRowPitch = 18.dp
    val MiniThumbWidth = 26.dp
    val MiniThumbHeight = 17.dp

    /** A group's layers stand 21 further in. */
    val Depth = 21.dp

    /** The plain menus open at the rows' left. */
    val RowsX = 28.dp
}

/** What Delete does to the layers it is tapped for (see [deleteDoes]). */
enum class DeleteDoes { DELETE, CLEAR, TELL }

/**
 * What Delete does to layers of which some are [locked], the canvas's only layer when [alone]: a locked
 * one stays, told about rather than passed over in silence; the only layer can't go and is cleared.
 */
fun deleteDoes(alone: Boolean, locked: Boolean): DeleteDoes = when {
    locked -> DeleteDoes.TELL
    alone -> DeleteDoes.CLEAR
    else -> DeleteDoes.DELETE
}

/** The [layers] that are locked among the [chosen] ones and what is inside those, a layer's group given by [parent]. */
fun <T> lockedAmong(layers: List<T>, chosen: (T) -> Boolean, id: (T) -> ULong, parent: (T) -> ULong?, locked: (T) -> Boolean): List<ULong> {
    val byId = layers.associateBy(id)
    fun within(l: T): Boolean {
        var at: T? = l
        repeat(layers.size) {
            val now = at ?: return false
            if (chosen(now)) return true
            at = parent(now)?.let(byId::get)
        }
        return false
    }
    return layers.filter { locked(it) && within(it) }.map(id)
}

/** Whether [session]'s canvas has one layer (or group) alone, its mask aside, and it can be cleared (text, or a filter, holds no paint). */
private fun onlyLayer(session: CanvasSession): Boolean =
    session.layers().filter { it.kind != LayerType.MASK }.let { it.size == 1 && !it[0].text && it[0].filter == null }

/** Delete on a locked layer: why not, and its Unlock ([unlock]). */
fun lockedDeleteAlert(unlock: () -> Unit) = AlertShown(
    tr("Locked layer selection"), tr("A locked layer can’t be deleted. Unlock it first."), tr("Unlock"), danger = false, icon = PcIcons.PageLocked, onAct = unlock,
)

/** Delete tapped for the [chosen] layers: done by [delete], or told about when one of them is locked. */
private fun deleteLayers(vm: PocketViewModel, session: CanvasSession, chosen: (LayerInfo) -> Boolean, delete: () -> Unit) {
    val locked = lockedAmong(session.layers(), chosen, { it.id }, { it.parent }, { it.locked })
    when (deleteDoes(onlyLayer(session), locked.isNotEmpty())) {
        DeleteDoes.TELL -> vm.alert = lockedDeleteAlert {
            locked.forEach { session.setLayerLocked(it, false) }
            vm.changed()
        }
        DeleteDoes.CLEAR -> {
            session.layers().firstOrNull(chosen)?.let { session.selectLayer(it.id) }
            session.clearLayer()
        }
        DeleteDoes.DELETE -> delete()
    }
}

/** The swiped row's buttons' left sides, from the row's left: Lock, Duplicate, Delete. */
fun swipeButtonsX(): List<Dp> = List(3) { LayerListSize.SwipeFirstX + LayerListSize.SwipePitch * it }

/** A row's height: a layer's 66, a group's 42 open or 79 closed. */
fun layerRowHeight(group: Boolean, collapsed: Boolean): Dp = when {
    !group -> PocketSize.LayerRowHeight
    collapsed -> LayerListSize.ClosedGroupRow
    else -> LayerListSize.GroupRow
}

/**
 * The rows the list shows of [items] (top first, a group's layers under it), each with its depth:
 * the layers of a closed group (or one inside a closed group) left out.
 */
fun <T> layerLines(items: List<T>, id: (T) -> ULong, parent: (T) -> ULong?, collapsed: (T) -> Boolean): List<Pair<T, Int>> {
    val byId = items.associateBy(id)
    fun depth(t: T): Int {
        var d = 0
        var p = parent(t)
        while (p != null && d < items.size) {
            d++
            p = byId[p]?.let(parent)
        }
        return d
    }
    fun hidden(t: T): Boolean {
        var p = parent(t)
        var n = 0
        while (p != null && n++ < items.size) {
            val g = byId[p] ?: return false
            if (collapsed(g)) return true
            p = parent(g)
        }
        return false
    }
    return items.filterNot(::hidden).map { it to depth(it) }
}

/** Layer Actions (…): one layer chosen, or several (picked through Select All). */
fun layerActionNames(several: Boolean): List<List<String>> =
    if (several) {
        listOf(listOf(tr("Deselect All")), listOf(tr("Group"), tr("Merge")), listOf(tr("Share"), tr("Duplicate")), listOf(tr("Delete")))
    } else {
        listOf(listOf(tr("Select All")), listOf(tr("Share"), tr("Duplicate")), listOf(tr("Delete")))
    }

/** A selected group's menu. */
val GROUP_OPTIONS by localized { listOf(tr("Rename"), tr("Ungroup"), tr("Flatten")) }

/** The swiped row's buttons' colours: light as measured (grey, red); dark from the panel's own. */
private data class SwipeColors(val grey: Color, val label: Color, val red: Color, val picked: Color, val bar: Color)

@Composable
private fun swipeColors(): SwipeColors {
    val c = LocalPocketColors.current
    return if (c.light) {
        SwipeColors(Color(0xFFE4E4E4), Color(0xFF565756), Color(0xFFFE473D), Color(0xFF7ABEF8), Color(0xFFD2D4D5))
    } else {
        SwipeColors(c.layerRow, c.rowText, Color(0xFFFE473D), c.accent.copy(alpha = 0.55f), c.thumb.copy(alpha = 0.4f))
    }
}

/**
 * The layers sheet: its title with Layer Actions (…, blue while several are picked) and Add (+),
 * the layers top first (the current one blue, those picked light blue; a group's layers in under
 * it), the background colour last. A tap on the current layer opens its options, on a group its
 * own; on the blend letter, the opacity and blend modes in the list's place. A row swiped left
 * shows Lock, Duplicate and Delete; held, it is dragged to another place.
 */
@Composable
fun LayersSheet(vm: PocketViewModel, session: CanvasSession) {
    val c = LocalPocketColors.current
    var detent by remember { mutableStateOf(Detent.Half) }
    var blend by remember { mutableStateOf<ULong?>(null) }
    // Layer opacity's QuickMenu button: the layer's opacity over its blend modes at once
    LaunchedEffect(vm.opacityAsked) {
        val asked = vm.opacityAsked ?: return@LaunchedEffect
        vm.opacityAsked = null
        blend = asked
    }
    var renaming by remember { mutableStateOf<ULong?>(null) }
    var swiped by remember { mutableStateOf<ULong?>(null) }
    var dragging by remember { mutableStateOf<ULong?>(null) }
    var dragged by remember { mutableFloatStateOf(0f) }
    // Back: the blend modes give the list back, a swiped row closes, then the sheet goes
    InnerBack(blend != null || swiped != null, vm) { if (blend != null) blend = null else swiped = null }
    val rev = vm.revision
    val layers = remember(rev) { session.layers() }
    val lines = remember(layers) { layerLines(layers, { it.id }, { it.parent }, { it.collapsed }) }
    val modes = remember { blendModes() }
    val several = layers.count { it.current || it.picked } > 1
    val density = LocalDensity.current
    val context = LocalContext.current
    val screenHeight = LocalConfiguration.current.screenHeightDp.dp
    val safeTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    val actionsAt = remember { AnchorBox() }
    val addAt = remember { AnchorBox() }
    // where each row lies on the screen, for a drag to land by and a menu to open from
    val rowsAt = remember { mutableMapOf<ULong, AnchorBox>() }
    val hover = remember { Hover() }
    fun changed() = vm.changed()
    PocketSheet(detent, { detent = it }, { vm.open(null) }, fill = c.layersSheet) {
        SheetHeader(tr("Layers"), onTitle = { blend = null }, titleX = PocketSize.SheetTitleInset) {
            Box(Modifier.anchored(actionsAt, density)) {
                RoundButton(PcIcons.More, tr("Layer Actions"), fill = if (several) c.accent else null, tint = if (several) c.onAccent else null) {
                    val at = actionsAt.at ?: return@RoundButton
                    vm.menu = glassMenu(layerActions(vm, session, several, context), at, screenHeight)
                }
            }
            // a layer at once; while plugins add kinds of layer or filter layers, a menu of them, as Layer Actions'
            Box(Modifier.anchored(addAt, density)) {
                RoundButton(PcIcons.Add, tr("Add a Layer")) {
                    val rows = newLayerRows(vm.plugins.plugins)
                    val at = addAt.at
                    if (rows.isEmpty() || at == null) {
                        session.addLayer()
                        changed()
                    } else {
                        // each row beside its glyph: a layer the app's, a kind or a filter layer its badge
                        val items = rows.map { row ->
                            val icon = if (row == NewLayerRow.Plain) PcIcons.MenuNewLayer else null
                            MenuItem(row.label, icon, badge = newLayerBadge(row, vm.plugins.plugins)) { addLayerRow(vm, session, row, at, screenHeight) }
                        }
                        vm.menu = glassMenu(listOf(items), at, screenHeight)
                    }
                }
            }
        }
        val b = blend?.let { id -> layers.firstOrNull { it.id == id } }
        Column(Modifier.verticalScroll(rememberScrollState(), enabled = dragging == null).padding(start = PocketSize.LayerRowsX - PocketSize.SheetInset, end = 20.dp)) {
            if (b != null) {
                BlendList(session, b, modes) { changed() }
            } else {
                for ((l, depth) in lines) {
                    val box = rowsAt.getOrPut(l.id) { AnchorBox() }
                    val group = l.kind == LayerType.GROUP
                    LayerLine(
                        session, l, depth, rev, modes.firstOrNull { it.id == l.blend }?.name ?: tr("Normal"),
                        open = swiped == l.id, renaming = renaming == l.id,
                        lift = if (dragging == l.id) dragged else null,
                        children = if (group && l.collapsed) layers.filter { it.parent == l.id } else emptyList(),
                        modifier = Modifier.anchored(box, density).pointerInput(l.id, lines) {
                            detectDragGesturesAfterLongPress(
                                onDragStart = {
                                    swiped = null
                                    dragging = l.id
                                    dragged = 0f
                                    hover.reset()
                                },
                                onDrag = { ch, d ->
                                    ch.consume()
                                    dragged += d.y
                                    val mid = (box.at?.centreY ?: 0.dp) + with(density) { dragged.toDp() }
                                    hover.over(lines.firstOrNull { (r, _) -> r.id != l.id && rowsAt[r.id]?.at?.let { mid in it.top..it.bottom } == true }?.first?.id)
                                },
                                onDragEnd = {
                                    val mid = (box.at?.centreY ?: 0.dp) + with(density) { dragged.toDp() }
                                    val shown = lines.mapNotNull { (r, _) -> rowsAt[r.id]?.at?.let { a -> ShownRow(r.id, a.top.value, a.bottom.value) } }
                                    val place = session.rowDrop(l.id, shown, mid.value, hover.held())
                                    session.dropRow(l.id, place)
                                    dragging = null
                                    dragged = 0f
                                    changed()
                                },
                                onDragCancel = {
                                    dragging = null
                                    dragged = 0f
                                },
                            )
                        }.pointerInput(l.id) {
                            var dx = 0f
                            detectHorizontalDragGestures(
                                onDragStart = { dx = 0f },
                                onDragEnd = {
                                    val opens = LayerListSize.SwipeOpens.toPx()
                                    if (dx < -opens) swiped = l.id else if (dx > opens && swiped == l.id) swiped = null
                                },
                            ) { _, d -> dx += d }
                        },
                        onTap = {
                            when {
                                swiped != null -> swiped = null
                                l.current && !several -> {
                                    val a = box.at ?: return@LayerLine
                                    // a plugin's layer: the core's options for its strokes (Recolour, Apply Brush, Rasterize...)
                                    val coreRows = if (!group && l.pluginKind != null) pluginLayerOptions(session.layerOptions(l.id)) else null
                                    val names = coreRows?.map { it.second } ?: if (group) GROUP_OPTIONS else layerOptionNames(l.text, l.filter != null)
                                    // the plugins' actions for a layer follow its own options
                                    val extra = if (group) emptyList() else pluginMenuItems(vm, PluginPlace.LAYER)
                                    val (x, y) = plainMenuOrigin(LayerListSize.RowsX, a.centreY, names.size + extra.size, screenHeight, safeTop)
                                    val items = if (coreRows != null) {
                                        coreRows.map { (option, label) ->
                                            MenuItem(label) { vm.layerOptionDone(l, layerOptionCommand(option, session, l)) { renaming = l.id } }
                                        }
                                    } else if (group) {
                                        listOf(
                                            MenuItem(tr("Rename")) { renaming = l.id },
                                            MenuItem(tr("Ungroup")) { session.ungroup(l.id); changed() },
                                            MenuItem(tr("Flatten")) { session.flattenGroup(l.id); changed() },
                                        )
                                    } else if (l.text || l.filter != null) {
                                        val acts = LAYER_OPTIONS.toMap()
                                        names.map { name ->
                                            MenuItem(tr(name)) {
                                                when (name) {
                                                    "Rename" -> renaming = l.id
                                                    "Edit Text" -> vm.editText(l)
                                                    "Filter Settings" -> vm.openFilterLayerSettings(l.id) // i18n: literal
                                                    "Rasterize" -> {
                                                        session.rasterizeLayer(l.id)
                                                        changed()
                                                    }
                                                    else -> acts[name]?.let { act -> vm.layerOptionDone(l, act(session, l)) { renaming = l.id } }
                                                }
                                            }
                                        }
                                    } else {
                                        LAYER_OPTIONS.map { (name, act) ->
                                            MenuItem(tr(name)) { vm.layerOptionDone(l, act(session, l)) { renaming = l.id } }
                                        }
                                    }
                                    vm.menu = MenuShown(listOf(items + extra), x, y, plain = true)
                                }
                                else -> { session.selectLayer(l.id); changed() }
                            }
                        },
                        onBlend = { blend = l.id },
                        onVisible = { session.setLayerVisible(l.id, !l.visible); changed() },
                        onChevron = { session.setGroupCollapsed(l.id, !l.collapsed); changed() },
                        onSwipe = { i ->
                            swiped = null
                            when (i) {
                                0 -> session.setLayerLocked(l.id, !l.locked)
                                1 -> session.duplicateLayer(l.id)
                                else -> deleteLayers(vm, session, { it.id == l.id }) { session.deleteLayer(l.id) }
                            }
                            changed()
                        },
                        onRename = { name ->
                            renaming = null
                            if (name != null && name.isNotBlank() && name != l.name) {
                                session.renameLayer(l.id, name.trim())
                                changed()
                            }
                        },
                    )
                }
                BackgroundRow(session, rev) { changed() }
            }
        }
    }
}

/** Which row a dragged one is over, and since when: held there a moment, it goes into it. */
private class Hover {
    private var id: ULong? = null
    private var since = 0L

    fun reset() {
        id = null
        since = 0L
    }

    fun over(row: ULong?) {
        if (row != id) {
            id = row
            since = SystemClock.uptimeMillis()
        }
    }

    fun held(): ULong? = id?.takeIf { SystemClock.uptimeMillis() - since >= (rowHoldSeconds() * 1000f).toLong() }
}

/** A row of + 's menu picked: the layer added above the current one, or (Filter Layer) the filters to pick from, hanging from + too. */
private fun addLayerRow(vm: PocketViewModel, session: CanvasSession, row: NewLayerRow, at: Anchor, screenHeight: Dp) {
    when (row) {
        NewLayerRow.Plain -> session.addLayer()
        is NewLayerRow.Kind -> session.addPluginLayer(row.key)
        NewLayerRow.Filter -> {
            val sections = filterLayerSections(vm.plugins.plugins)
            // the filter picked: its layer added, and its settings opened at once
            if (sections.isNotEmpty()) vm.menu = glassMenu(sections.map { s -> s.map { (id, label) -> MenuItem(label) { vm.addFilterLayer(id) } } }, at, screenHeight)
            return
        }
    }
    vm.changed()
}

/** Layer Actions' rows: what each does to the chosen layers. */
private fun layerActions(vm: PocketViewModel, session: CanvasSession, several: Boolean, context: Context): List<List<MenuItem>> {
    val current = session.layers().firstOrNull { it.current }
    fun done() = vm.changed()
    val acts = mapOf(
        tr("Select All") to MenuItem(tr("Select All"), PcIcons.MenuSelectAll) { session.pickAllLayers(); done() },
        tr("Deselect All") to MenuItem(tr("Deselect All"), PcIcons.MenuSelectAll) { current?.let { session.selectLayer(it.id) }; done() },
        tr("Group") to MenuItem(tr("Group"), PcIcons.MenuGroup) { session.groupPicked(); done() },
        tr("Merge") to MenuItem(tr("Merge"), PcIcons.MenuMerge) { session.mergePicked(); done() },
        tr("Share") to MenuItem(tr("Share"), PcIcons.MenuShare) { shareLayers(vm, session, context) },
        tr("Duplicate") to MenuItem(tr("Duplicate"), PcIcons.MenuDuplicate) {
            if (several) session.duplicatePicked() else current?.let { session.duplicateLayer(it.id) }
            done()
        },
        tr("Delete") to MenuItem(tr("Delete"), PcIcons.MenuTrash, danger = true) {
            deleteLayers(vm, session, { it.current || (several && it.picked) }) {
                if (several) session.deletePicked() else current?.let { session.deleteLayer(it.id) }
            }
            done()
        },
    )
    // the plugins' actions for the Layers panel, a section of their own at the foot
    return layerActionNames(several).map { section -> section.map { acts.getValue(it) } } + listOfNotNull(pluginMenuItems(vm, PluginPlace.LAYERS).takeIf { it.isNotEmpty() })
}

/** The chosen layers as PNG files, handed to the app the user picks. */
private fun shareLayers(vm: PocketViewModel, session: CanvasSession, context: Context) {
    vm.viewModelScope.launch {
        val files = withContext(Dispatchers.IO) {
            runCatching { session.exportChosenPngs(freshShareFolder(context, "layers").path).map(::File) }.getOrNull()
        }
        if (files.isNullOrEmpty()) vm.say(tr("Share"), tr("the layers couldn't be written")) else shareFiles(context, files)
    }
}

/** Layer [id]'s opacity dragged: one undo step for the whole drag, made as it is let go. */
class OpacityDrag(private val session: CanvasSessionInterface, private val id: ULong) {
    private var last: Float? = null

    fun moved(opacity: Float) {
        last = opacity
        session.setLayerOpacity(id, opacity, false)
    }

    fun letGo() {
        last?.let { session.setLayerOpacity(id, it, true) }
        last = null
    }
}

/** Opacity over the blend modes, the layer's own blue. */
@Composable
private fun BlendList(session: CanvasSession, l: LayerInfo, modes: List<io.github.artcraftandroid.procraft.core.BlendModeInfo>, changed: () -> Unit) {
    val c = LocalPocketColors.current
    val drag = remember(l.id) { OpacityDrag(session, l.id) }
    SliderRow(tr("Opacity"), l.opacity, percentText(l.opacity), Dp.Unspecified, onLet = { drag.letGo(); changed() }) { drag.moved(it); changed() }
    // the list closed with the finger still down
    DisposableEffect(drag) { onDispose { drag.letGo() } }
    for (m in modes) {
        val on = m.id == l.blend
        Row(
            Modifier.fillMaxWidth().height(37.5.dp).clip(SmoothCornerShape(10.dp)).background(if (on) c.accent else Color.Transparent)
                .clickable { session.setLayerBlend(l.id, m.id); changed() }.padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) { Text(m.name, color = if (on) c.onAccent else c.rowText, fontSize = 17.sp) }
    }
}

/**
 * A row of the list at [depth]: a layer (thumbnail, name, blend letter, visibility) or a group
 * (a bar or, closed, a miniature of its layers; its chevron). Swiped [open], its content slides
 * left over Lock, Duplicate and Delete; [lift] is how far it is being dragged.
 */
@Composable
private fun LayerLine(
    session: CanvasSession,
    l: LayerInfo,
    depth: Int,
    rev: Int,
    blend: String,
    open: Boolean,
    renaming: Boolean,
    lift: Float?,
    children: List<LayerInfo>,
    modifier: Modifier,
    onTap: () -> Unit,
    onBlend: () -> Unit,
    onVisible: () -> Unit,
    onChevron: () -> Unit,
    onSwipe: (Int) -> Unit,
    onRename: (String?) -> Unit,
) {
    val c = LocalPocketColors.current
    val k = swipeColors()
    val s = LayerListSize
    val group = l.kind == LayerType.GROUP
    val tall = layerRowHeight(group, l.collapsed)
    val shift by animateDpAsState(if (open) -s.SwipeShift else 0.dp, label = "swipe")
    val ink = if (l.current || l.picked) c.onAccent else c.rowText
    val fill = when {
        l.current -> c.accent
        l.picked -> k.picked
        else -> c.layerRow
    }
    Box(
        modifier.padding(start = s.Depth * depth, bottom = PocketSize.LayerPitch - PocketSize.LayerRowHeight).fillMaxWidth().height(tall)
            .graphicsLayer { if (lift != null) { translationY = lift; shadowElevation = 12f } },
    ) {
        if (open || shift != 0.dp) {
            for ((i, x) in swipeButtonsX().withIndex()) {
                val label = listOf(if (l.locked) tr("Unlock") else tr("Lock"), tr("Duplicate"), if (onlyLayer(session)) tr("Clear") else tr("Delete"))[i]
                Box(
                    Modifier.offset(x = x).size(s.SwipeButton, tall).clip(SmoothCornerShape(s.SwipeCorner)).background(if (i == 2) k.red else k.grey)
                        .clickable { onSwipe(i) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(label, color = if (i == 2) Color.White else k.label, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                }
            }
        }
        Row(
            // a plugin's label down its left edge, as on the Full interface
            Modifier.offset(x = shift).fillMaxWidth().fillMaxHeight().clip(SmoothCornerShape(12.dp)).background(fill).labelled(l).clickable(onClick = onTap),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (group) {
                if (l.collapsed) Miniature(children, Modifier.padding(start = s.MiniX)) else {
                    Box(Modifier.padding(start = s.GroupBarX).size(s.GroupBarWidth, s.GroupBar).clip(SmoothCornerShape(2.dp)).background(k.bar))
                }
                Spacer(Modifier.width(PocketSize.LayerNameX - PocketSize.LayerRowsX - s.GroupBarX - s.GroupBarWidth))
            } else {
                LayerThumb(session, l, rev)
                Spacer(Modifier.width(PocketSize.LayerNameX - PocketSize.LayerRowsX - PocketSize.LayerThumbWidth - 3.7.dp))
            }
            Box(Modifier.weight(1f)) {
                if (renaming) NameField(l.name, ink, onRename) else Text(l.name, color = ink, fontSize = 17.sp, maxLines = 1)
            }
            Box(
                Modifier.size(PocketSize.LayerTouchWidth, PocketSize.LayerTouchHeight).clickable(onClick = if (group) onChevron else onBlend),
                contentAlignment = Alignment.Center,
            ) {
                if (group) {
                    Icon(if (l.collapsed) PcIcons.ChevronRight else PcIcons.ChevronDown, if (l.collapsed) tr("Open group") else tr("Close group"), Modifier.size(20.dp), tint = ink)
                } else {
                    Text(blendLetter(blend), color = ink, fontSize = 15.sp, fontWeight = FontWeight.Bold)
                }
            }
            CheckBox(l.visible, ink, onVisible)
        }
    }
}

/** A layer's thumbnail, read off the main thread; a plugin's layer's with its kind's badge. */
@Composable
private fun LayerThumb(session: CanvasSession, l: LayerInfo, rev: Int) {
    val c = LocalPocketColors.current
    val thumb by produceState<ImageBitmap?>(null, l.id, rev) {
        value = withContext(Dispatchers.IO) { session.layerThumbnail(l.id, 174u)?.toImageBitmap() }
    }
    Box(Modifier.padding(start = 3.7.dp).size(PocketSize.LayerThumbWidth, PocketSize.LayerThumbHeight).clip(SmoothCornerShape(8.dp)).background(c.thumb)) {
        thumb?.let { Image(it, l.name, Modifier.size(PocketSize.LayerThumbWidth, PocketSize.LayerThumbHeight), contentScale = ContentScale.Fit) }
        // a plugin's layer or a filter layer: its kind's badge in its corner, as on the Full interface
        l.pluginBadge?.let { ThumbnailBadge(it) }
    }
}

/** A closed group's picture: its layers' rows drawn small, 18 apart. */
@Composable
private fun Miniature(children: List<LayerInfo>, modifier: Modifier) {
    val c = LocalPocketColors.current
    val s = LayerListSize
    Column(modifier.size(s.MiniWidth, s.MiniHeight).clip(SmoothCornerShape(6.dp)).padding(top = 1.dp)) {
        for (child in children.take((s.MiniHeight / s.MiniRowPitch).toInt())) {
            Row(Modifier.height(s.MiniRowPitch), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(s.MiniThumbWidth, s.MiniThumbHeight).clip(SmoothCornerShape(2.dp)).background(c.thumb))
                Spacer(Modifier.width(6.dp))
                Text(child.name, Modifier.width(32.dp), color = c.rowText, fontSize = 6.sp, maxLines = 1)
                Text("N", color = c.rowText, fontSize = 5.sp, fontWeight = FontWeight.Bold) // i18n: literal
                Spacer(Modifier.width(4.dp))
                Box(Modifier.size(6.dp).clip(SmoothCornerShape(1.5.dp)).background(if (child.visible) c.rowText else Color.Transparent).border(0.5.dp, c.rowText, SmoothCornerShape(1.5.dp)))
            }
        }
    }
}

/** The name being typed in place of the row's, kept at Done (or dropped when left empty). */
@Composable
private fun NameField(name: String, ink: Color, onDone: (String?) -> Unit) {
    var text by remember(name) { mutableStateOf(name) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    BasicTextField(
        text, { text = it }, Modifier.fillMaxWidth().focusRequester(focus),
        textStyle = TextStyle(color = ink, fontSize = 17.sp), singleLine = true, cursorBrush = SolidColor(ink),
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done), keyboardActions = KeyboardActions(onDone = { onDone(text) }),
    )
}

@Composable
private fun CheckBox(on: Boolean, ink: Color, onTap: () -> Unit) {
    Box(Modifier.size(PocketSize.LayerTouchWidth, PocketSize.LayerTouchHeight).clickable(onClick = onTap), contentAlignment = Alignment.Center) {
        Box(Modifier.size(22.dp).clip(SmoothCornerShape(6.dp)).background(if (on) ink else Color.Transparent).border(1.5.dp, ink, SmoothCornerShape(6.dp)), contentAlignment = Alignment.Center) {
            if (on) Icon(PcIcons.Tick, null, Modifier.size(18.dp), tint = if (ink == Color.White) Color(0xFF0A8BFD) else Color.White)
        }
    }
}

@Composable
private fun BackgroundRow(session: CanvasSession, rev: Int, changed: () -> Unit) {
    val c = LocalPocketColors.current
    val bg = remember(rev) { session.background() }
    Row(
        Modifier.fillMaxWidth().height(PocketSize.BackgroundRowHeight).clip(SmoothCornerShape(12.dp)).background(c.layerRow),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.padding(start = 8.dp).size(PocketSize.LayerThumbWidth - 8.dp, 34.dp).clip(SmoothCornerShape(8.dp)).background(Color(bg.r, bg.g, bg.b)))
        Spacer(Modifier.width(12.dp))
        Text(tr("Background color"), Modifier.weight(1f), color = c.rowText, fontSize = 17.sp)
        CheckBox(bg.visible, c.rowText) { session.setBackgroundVisible(!bg.visible); changed() }
    }
}
