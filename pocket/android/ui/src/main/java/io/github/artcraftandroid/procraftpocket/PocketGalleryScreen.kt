package io.github.artcraftandroid.procraftpocket

import android.graphics.BitmapFactory
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.CanvasPreset
import io.github.artcraftandroid.procraft.core.presetLabel
import io.github.artcraftandroid.procraft.core.profileChip
import io.github.artcraftandroid.procraft.core.standardPresets
import io.github.artcraftandroid.procraft.ui.PcIcons
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The gallery: the wordmark, the artworks two across (three turned), and the toolbar at the bottom right. */
@Composable
fun PocketGallery(vm: PocketViewModel) {
    val c = LocalPocketColors.current
    val metrics = LocalContext.current.resources.displayMetrics
    var selecting by remember { mutableStateOf(false) }
    var picked by remember { mutableStateOf(emptySet<String>()) }
    var deleting by remember { mutableStateOf(false) }
    BoxWithConstraints(Modifier.fillMaxSize().background(c.gallery)) {
        val insets = WindowInsets.safeDrawing.asPaddingValues()
        val top = insets.calculateTopPadding()
        val landscape = maxWidth > maxHeight
        val side = insets.calculateLeftPadding(androidx.compose.ui.unit.LayoutDirection.Ltr)
        val grid = galleryGrid(maxWidth, landscape, side)
        Column(Modifier.fillMaxSize()) {
            Wordmark(Modifier.padding(start = if (landscape) side else PocketSize.GalleryTitleX, top = if (landscape) 26.dp else top + 26.dp))
            LazyVerticalGrid(
                GridCells.Fixed(grid.columns),
                Modifier.fillMaxSize(),
                contentPadding = PaddingValues(start = grid.left, end = grid.left, top = 4.dp, bottom = 96.dp),
                horizontalArrangement = Arrangement.spacedBy(PocketSize.GalleryGap),
                verticalArrangement = Arrangement.spacedBy(PocketSize.GalleryGap),
            ) {
                items(vm.items, key = { it.dir }) { item ->
                    GalleryCell(item, grid, selecting, item.dir in picked) {
                        if (selecting) picked = if (item.dir in picked) picked - item.dir else picked + item.dir else if (!vm.busy) vm.open(item)
                    }
                }
            }
        }
        val bottom = insets.calculateBottomPadding().coerceAtLeast(16.dp)
        Row(
            Modifier.align(Alignment.BottomEnd).padding(end = PocketSize.GalleryNewRight, bottom = bottom),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(PocketSize.GalleryToolbarToNew),
        ) {
            val tools: List<Pair<ImageVector, () -> Unit>> = if (!selecting) {
                listOf(PcIcons.MenuCheckCircle to { selecting = true }, PcIcons.Folder to {}, PcIcons.MenuPhoto to {})
            } else {
                listOf(
                    PcIcons.CardStack to { vm.stackArtworks(picked); picked = emptySet() },
                    PcIcons.Preview to {},
                    PcIcons.ShareOut to {},
                    PcIcons.Duplicate to { vm.duplicateArtworks(picked); picked = emptySet() },
                    PcIcons.Trash to { if (picked.isNotEmpty()) deleting = true },
                )
            }
            Row(
                Modifier.height(PocketSize.GalleryToolbarHeight).shadow(6.dp, CircleShape).clip(CircleShape).background(c.glass).padding(horizontal = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                for ((icon, act) in tools) {
                    Box(Modifier.size(PocketSize.GalleryToolbarPitch, 45.dp).clickable(onClick = act), contentAlignment = Alignment.Center) {
                        Icon(icon, null, Modifier.size(30.dp), tint = c.glyph)
                    }
                }
            }
            Box(
                Modifier.size(PocketSize.GalleryNewButton).shadow(6.dp, CircleShape).clip(CircleShape).background(if (selecting) c.accent else c.glass)
                    .clickable {
                        if (selecting) {
                            selecting = false
                            picked = emptySet()
                        } else {
                            vm.newCanvasOpen = true
                        }
                    },
                contentAlignment = Alignment.Center,
            ) {
                Icon(if (selecting) PcIcons.Tick else PcIcons.Add, null, Modifier.size(30.dp), tint = if (selecting) c.onAccent else c.glyph)
            }
        }
        if (vm.newCanvasOpen) NewCanvasSheet(vm, metrics.widthPixels, metrics.heightPixels)
        if (vm.customCanvasOpen) CustomCanvasPage(vm)
        if (deleting) {
            AlertDialog(
                onDismissRequest = { deleting = false },
                title = { Text(if (picked.size == 1) "Delete this artwork?" else "Delete these artworks?") },
                text = { Text("You can't undo this.") },
                confirmButton = {
                    TextButton(onClick = {
                        vm.deleteArtworks(picked)
                        picked = emptySet()
                        deleting = false
                    }) { Text("Delete", color = c.danger) }
                },
                dismissButton = { TextButton(onClick = { deleting = false }) { Text("Cancel") } },
            )
        }
    }
}

/** The app's name as the gallery's title: the first word bold, the second regular. */
@Composable
private fun Wordmark(modifier: Modifier) {
    val c = LocalPocketColors.current
    Text(
        buildAnnotatedString {
            withStyle(SpanStyle(fontWeight = FontWeight.Bold)) { append("ProCraft") }
            append(" Pocket")
        },
        modifier.height(42.dp), color = c.galleryTitle, fontSize = 34.sp,
    )
}

@Composable
private fun GalleryCell(item: GalleryItem, grid: GalleryGrid, selecting: Boolean, picked: Boolean, onTap: () -> Unit) {
    val c = LocalPocketColors.current
    Box(Modifier.size(grid.cell).clickable(onClick = onTap)) {
        val (w, h) = thumbnailFit(item.width, item.height, grid.thumbBox, grid.cell)
        Box(Modifier.fillMaxWidth().height(PocketSize.GalleryNameTop - 12.dp), contentAlignment = Alignment.BottomCenter) {
            Box(Modifier.padding(bottom = 10.dp).size(w, h).shadow(4.dp, RoundedCornerShape(2.dp))) {
                Thumbnail(item)
                if (selecting) {
                    Box(
                        Modifier.align(Alignment.BottomStart).padding(5.dp).size(20.dp).clip(CircleShape)
                            .background(if (picked) c.accent else androidx.compose.ui.graphics.Color.Transparent)
                            .border(1.5.dp, androidx.compose.ui.graphics.Color.White, CircleShape),
                        contentAlignment = Alignment.Center,
                    ) { if (picked) Icon(PcIcons.Tick, null, Modifier.size(16.dp), tint = c.onAccent) }
                }
            }
        }
        Column(Modifier.fillMaxWidth().offset(y = PocketSize.GalleryNameTop - 3.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(item.name, color = c.galleryName, fontSize = 13.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text("${item.width} × ${item.height}px", color = c.gallerySize, fontSize = 10.5.sp, maxLines = 1)
        }
    }
}

@Composable
private fun Thumbnail(item: GalleryItem) {
    val picture by produceState<ImageBitmap?>(null, item.dir, item.modifiedMs) {
        value = withContext(Dispatchers.IO) { BitmapFactory.decodeFile(item.thumbnail.path)?.asImageBitmap() }
    }
    Box(Modifier.fillMaxSize().background(androidx.compose.ui.graphics.Color.White)) {
        picture?.let { Image(it, item.name, Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
    }
}

/**
 * The new-canvas sheet: its title and a round button for a preset of one's own, the screen's
 * own size in a group of its own, then the presets; a tap on a row makes the canvas at once.
 */
@Composable
private fun NewCanvasSheet(vm: PocketViewModel, screenWidth: Int, screenHeight: Int) {
    var detent by remember { mutableStateOf(Detent.Half) }
    val presets = remember { standardPresets() }
    val (sw, sh) = screenCanvas(screenWidth, screenHeight)
    PocketSheet(detent, { detent = it }, { vm.newCanvasOpen = false }, dim = true) {
        SheetHeader("New canvas") { RoundButton(PcIcons.Add, "Create New Canvas Preset") { vm.openCustomCanvas() } }
        Column(Modifier.verticalScroll(rememberScrollState())) {
            RowGroup {
                GroupRow("Screen Size", onClick = { vm.newCanvas(screenWidth, screenHeight) }) {
                    ValuePill("sRGB")
                    Spacer(Modifier.size(6.dp))
                    ValuePill("$sw × ${sh}px")
                }
            }
            RowGroup {
                for (p in presets + vm.userPresets) PresetRow(p) { vm.newCanvas(p) }
            }
        }
    }
}

@Composable
private fun PresetRow(p: CanvasPreset, onTap: () -> Unit) {
    GroupRow(p.name, onClick = onTap) {
        ValuePill(profileChip(p.profile))
        Spacer(Modifier.size(6.dp))
        ValuePill(presetLabel(p))
    }
}
