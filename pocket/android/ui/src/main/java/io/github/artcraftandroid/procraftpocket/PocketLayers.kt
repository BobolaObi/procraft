package io.github.artcraftandroid.procraftpocket

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.LayerInfo
import io.github.artcraftandroid.procraft.core.blendModes
import io.github.artcraftandroid.procraft.ui.PcIcons
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** What the layers sheet shows over its list: nothing, the actions menu, a layer's options, or its blend. */
private sealed interface LayersView {
    data object List : LayersView
    data object Actions : LayersView
    data class Options(val id: ULong) : LayersView
    data class Blend(val id: ULong) : LayersView
}

/** A layer's options, in the phone's order: what each does, by the core. */
val LAYER_OPTIONS: List<Pair<String, (CanvasSession, LayerInfo) -> Unit>> = listOf(
    "Rename" to { _, _ -> },
    "Select" to { s, l -> s.selectLayerContents(l.id) },
    "Copy" to { s, _ -> s.copyLayer() },
    "Fill Layer" to { s, l -> s.fillLayer(l.id) },
    "Clear" to { s, _ -> s.clearLayer() },
    "Alpha Lock" to { s, l -> s.setLayerAlphaLock(l.id, !l.alphaLock) },
    "Mask" to { s, l -> s.addMask(l.id) },
    "Clipping Mask" to { s, l -> s.setLayerClipped(l.id, !l.clipped) },
    "Invert" to { s, l -> s.invertLayer(l.id) },
    "Reference" to { s, l -> s.setLayerReference(l.id, !l.reference) },
    "Merge Down" to { s, l -> s.mergeDown(l.id) },
    "Combine Down" to { s, l -> s.combineDown(l.id) },
)

/** A blend mode's letter on a layer's row (Normal shows N). */
fun blendLetter(name: String): String = name.firstOrNull()?.uppercase() ?: "N"

/**
 * The layers sheet: its title with Layer Actions (…) and Add (+), the layers top first (the
 * current one blue), the background colour last. A tap on the current layer opens its options; on
 * its blend letter, the opacity and blend modes in the list's place.
 */
@Composable
fun LayersSheet(vm: PocketViewModel, session: CanvasSession) {
    val c = LocalPocketColors.current
    var detent by remember { mutableStateOf(Detent.Half) }
    var view by remember { mutableStateOf<LayersView>(LayersView.List) }
    val rev = vm.revision
    val layers = remember(rev) { session.layers() }
    val modes = remember { blendModes() }
    PocketSheet(detent, { detent = it }, { vm.open(null) }, fill = c.layersSheet) {
        SheetHeader("Layers", onTitle = { view = LayersView.List }) {
            RoundButton(PcIcons.More, "Layer Actions") { view = if (view == LayersView.Actions) LayersView.List else LayersView.Actions }
            RoundButton(PcIcons.Add, "Add a Layer") { session.addLayer(); vm.changed() }
        }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(start = PocketSize.LayerRowsX - PocketSize.SheetInset, end = 20.dp)) {
            when (val v = view) {
                LayersView.Actions -> Menu(listOf(
                    "Select All" to { session.pickAllLayers(); Unit },
                    "Share" to {},
                    "Duplicate" to { layers.firstOrNull { it.current }?.let { session.duplicateLayer(it.id) }; Unit },
                    "Delete" to { layers.firstOrNull { it.current }?.let { session.deleteLayer(it.id) }; Unit },
                ), danger = "Delete") { view = LayersView.List; vm.changed() }
                is LayersView.Options -> layers.firstOrNull { it.id == v.id }?.let { l ->
                    Menu(LAYER_OPTIONS.map { (name, act) -> name to { act(session, l) } }) { view = LayersView.List; vm.changed() }
                }
                is LayersView.Blend -> layers.firstOrNull { it.id == v.id }?.let { l ->
                    SliderRow("Opacity", l.opacity, percentText(l.opacity), 334.dp) { session.setLayerOpacity(l.id, it, true); vm.changed() }
                    for (m in modes) {
                        val on = m.id == l.blend
                        Row(
                            Modifier.fillMaxWidth().height(37.5.dp).clip(RoundedCornerShape(10.dp)).background(if (on) c.accent else Color.Transparent)
                                .clickable { session.setLayerBlend(l.id, m.id); vm.changed() }.padding(horizontal = 12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) { Text(m.name, color = if (on) c.onAccent else c.rowText, fontSize = 17.sp) }
                    }
                }
                LayersView.List -> {
                    for (l in layers) {
                        LayerRow(session, l, rev, modes.firstOrNull { it.id == l.blend }?.name ?: "Normal",
                            onTap = { if (l.current) view = LayersView.Options(l.id) else { session.selectLayer(l.id); vm.changed() } },
                            onBlend = { view = LayersView.Blend(l.id) },
                            onVisible = { session.setLayerVisible(l.id, !l.visible); vm.changed() })
                    }
                    BackgroundRow(session, rev) { vm.changed() }
                }
            }
        }
    }
}

@Composable
private fun LayerRow(session: CanvasSession, l: LayerInfo, rev: Int, blend: String, onTap: () -> Unit, onBlend: () -> Unit, onVisible: () -> Unit) {
    val c = LocalPocketColors.current
    val ink = if (l.current) c.onAccent else c.rowText
    val thumb by produceState<ImageBitmap?>(null, l.id, rev) {
        value = withContext(Dispatchers.IO) { session.layerThumbnail(l.id, 174u)?.toImageBitmap() }
    }
    Row(
        Modifier.padding(bottom = PocketSize.LayerPitch - PocketSize.LayerRowHeight).fillMaxWidth().height(PocketSize.LayerRowHeight)
            .clip(RoundedCornerShape(12.dp)).background(if (l.current) c.accent else c.layerRow).clickable(onClick = onTap),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.padding(start = 3.7.dp).size(PocketSize.LayerThumbWidth, PocketSize.LayerThumbHeight).clip(RoundedCornerShape(8.dp)).background(c.thumb)) {
            thumb?.let { Image(it, l.name, Modifier.size(PocketSize.LayerThumbWidth, PocketSize.LayerThumbHeight), contentScale = ContentScale.Fit) }
        }
        Spacer(Modifier.width(PocketSize.LayerNameX - PocketSize.LayerRowsX - PocketSize.LayerThumbWidth - 3.7.dp))
        Text(l.name, Modifier.weight(1f), color = ink, fontSize = 17.sp, maxLines = 1)
        Box(Modifier.size(PocketSize.LayerTouchWidth, PocketSize.LayerTouchHeight).clickable(onClick = onBlend), contentAlignment = Alignment.Center) {
            Text(blendLetter(blend), color = ink, fontSize = 15.sp, fontWeight = FontWeight.Bold)
        }
        CheckBox(l.visible, ink, onVisible)
    }
}

@Composable
private fun CheckBox(on: Boolean, ink: Color, onTap: () -> Unit) {
    Box(Modifier.size(PocketSize.LayerTouchWidth, PocketSize.LayerTouchHeight).clickable(onClick = onTap), contentAlignment = Alignment.Center) {
        Box(Modifier.size(22.dp).clip(RoundedCornerShape(6.dp)).background(if (on) ink else Color.Transparent).border(1.5.dp, ink, RoundedCornerShape(6.dp)), contentAlignment = Alignment.Center) {
            if (on) Icon(PcIcons.Tick, null, Modifier.size(18.dp), tint = if (ink == Color.White) Color(0xFF0A8BFD) else Color.White)
        }
    }
}

@Composable
private fun BackgroundRow(session: CanvasSession, rev: Int, changed: () -> Unit) {
    val c = LocalPocketColors.current
    val bg = remember(rev) { session.background() }
    Row(
        Modifier.fillMaxWidth().height(PocketSize.BackgroundRowHeight).clip(RoundedCornerShape(12.dp)).background(c.layerRow),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.padding(start = 8.dp).size(PocketSize.LayerThumbWidth - 8.dp, 34.dp).clip(RoundedCornerShape(8.dp)).background(Color(bg.r, bg.g, bg.b)))
        Spacer(Modifier.width(12.dp))
        Text("Background color", Modifier.weight(1f), color = c.rowText, fontSize = 17.sp)
        CheckBox(bg.visible, c.rowText) { session.setBackgroundVisible(!bg.visible); changed() }
    }
}

/** A popup's rows: a name each, [danger] in red; a tap does it and closes the popup. */
@Composable
private fun Menu(rows: List<Pair<String, () -> Unit>>, danger: String? = null, done: () -> Unit) {
    val c = LocalPocketColors.current
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(c.row)) {
        for ((name, act) in rows) {
            Text(
                name,
                Modifier.fillMaxWidth().height(38.dp).clickable { act(); done() }.padding(horizontal = 16.dp, vertical = 9.dp),
                color = if (name == danger) c.danger else c.rowText, fontSize = 16.sp,
            )
        }
    }
}
