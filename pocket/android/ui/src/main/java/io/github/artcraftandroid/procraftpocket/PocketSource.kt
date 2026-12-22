package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.canvas.uprightPicture
import io.github.artcraftandroid.procraft.tr
import android.graphics.Bitmap
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.SourceKind
import io.github.artcraftandroid.procraft.core.curveSamples
import io.github.artcraftandroid.procraft.core.studioLibraryImage
import io.github.artcraftandroid.procraft.core.studioSourceLibrary
import io.github.artcraftandroid.procraft.ui.PcIcons
import kotlin.math.sqrt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The brush studio's pressure curve and its Shape and Grain sources, as measured on a 390 × 844-pt
 * phone: the curve a 266-pt square of its nodes' centres (96-362 across, 460-726 down) with no
 * box or grid; a source a 298 × 61 rounded row, its name bold at 24 in and its picture 43 across,
 * 16.7 in from the right.
 */
object SourceSize {
    // the curve: its nodes' square 266, from 9 under its row's top, the row's foot 8 under it (23
    // above the next row); nodes 16 across (a ring round a blue middle), the line 1 grey
    val CurveSquare = 266.dp
    val CurveTop = 9.dp
    val CurveFoot = 8.dp
    val Node = 16.dp
    val NodeMiddle = 10.dp

    // a source's row: a section's first (8 under the pane's top), 16 before the pane's column (80 on
    // the screen); its picture's corners 9
    val RowWidth = 298.dp
    val RowHeight = 61.dp
    val RowCorner = 16.dp
    val RowBefore = 16.dp
    val NameX = 24.dp
    val Picture = 43.dp
    val PictureEnd = 16.7.dp
    val PictureCorner = 9.dp
}

/** The size of a picture a source is made from (a power of two the core keeps whole). */
const val SOURCE_SIDE = 512

/** The pressure curve: drag a node, touch elsewhere to add one, tap a node to take it away (the ends stay). */
@Composable
fun PressureCurveRow(session: CanvasSession, tick: Int, changed: () -> Unit) {
    val c = LocalPocketColors.current
    val points = remember(tick) { session.studioCurve().chunked(2).filter { it.size == 2 }.map { Offset(it[0], it[1]) } }
    val samples = remember(points) { curveSamples(points.flatMap { listOf(it.x, it.y) }, 129u) }
    val pts by rememberUpdatedState(points)
    val done by rememberUpdatedState(changed)
    // as tall as measured; across a wider phone it widens, its margins kept
    val extra = LocalWidthExtra.current
    val side = SourceSize.CurveSquare
    Box(Modifier.width(stretched(PocketSize.StudioRowWidth, extra)).height(SourceSize.CurveTop + side + SourceSize.CurveFoot)) {
        Canvas(
            Modifier.offset(y = SourceSize.CurveTop).size(stretched(side, extra), side).pointerInput(Unit) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    if (pts.size < 2) return@awaitEachGesture
                    fun toCurve(p: Offset) = Offset((p.x / size.width).coerceIn(0f, 1f), (1f - p.y / size.height).coerceIn(0f, 1f))
                    val reach = SourceSize.Node.toPx() * 1.5f
                    var list = pts.toMutableList()
                    var index = list.indexOfFirst { (Offset(it.x * size.width, (1f - it.y) * size.height) - down.position).getDistance() <= reach }
                    val added = index < 0
                    if (added) {
                        val at = toCurve(down.position)
                        list.add(at)
                        list.sortBy { it.x }
                        index = list.indexOf(at)
                        session.setStudioCurve(list.flatMap { listOf(it.x, it.y) })
                        done()
                    }
                    var moved = false
                    while (true) {
                        val ev = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                        if (!ev.pressed) break
                        if (!moved && (ev.position - down.position).getDistance() < viewConfiguration.touchSlop) continue
                        moved = true
                        val p = toCurve(ev.position)
                        // the ends keep to their sides; the others stay between their neighbours
                        val lo = if (index == 0) 0f else list[index - 1].x
                        val hi = if (index == list.size - 1) 1f else list[index + 1].x
                        val x = when (index) {
                            0 -> 0f
                            list.size - 1 -> 1f
                            else -> p.x.coerceIn(lo, hi)
                        }
                        list = list.toMutableList().also { it[index] = Offset(x, p.y) }
                        session.setStudioCurve(list.flatMap { listOf(it.x, it.y) })
                        done()
                        ev.consume()
                    }
                    if (!moved && !added && index > 0 && index < list.size - 1) {
                        list.removeAt(index)
                        session.setStudioCurve(list.flatMap { listOf(it.x, it.y) })
                        done()
                    }
                }
            },
        ) {
            val w = size.width
            val h = size.height
            val path = Path()
            val last = (samples.size - 1).coerceAtLeast(1)
            samples.forEachIndexed { i, v ->
                val x = w * i / last
                val y = (1f - v.coerceIn(0f, 1f)) * h
                if (i == 0) path.moveTo(x, y) else path.lineTo(x, y)
            }
            drawPath(path, c.secondaryText, style = Stroke(1.dp.toPx(), cap = StrokeCap.Round))
            for (p in points) {
                val at = Offset(p.x * w, (1f - p.y) * h)
                drawCircle(Color.White, SourceSize.Node.toPx() / 2f, at)
                drawCircle(c.accent, SourceSize.NodeMiddle.toPx() / 2f, at)
            }
        }
    }
}

/** A source's row: its name and its picture; a tap opens its editor. */
@Composable
fun SourceRow(session: CanvasSession, kind: SourceKind, label: String, tick: Int, onOpen: () -> Unit) {
    val c = LocalPocketColors.current
    val picture by produceState<ImageBitmap?>(null, tick, kind) { value = withContext(Dispatchers.IO) { greyPicture(session.studioSource(kind)) } }
    Box(
        Modifier.offset(x = -SourceSize.RowBefore).size(stretched(SourceSize.RowWidth, LocalWidthExtra.current), SourceSize.RowHeight).clip(SmoothCornerShape(SourceSize.RowCorner))
            .background(c.row).clickable(onClick = onOpen),
    ) {
        Text(label, Modifier.align(Alignment.CenterStart).padding(start = SourceSize.NameX), color = c.title, fontSize = 17.sp, fontWeight = FontWeight.Bold, maxLines = 1)
        Box(Modifier.align(Alignment.CenterEnd).padding(end = SourceSize.PictureEnd).size(SourceSize.Picture).clip(SmoothCornerShape(SourceSize.PictureCorner)).background(Color.Black)) {
            picture?.let { Image(it, label, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
        }
    }
}

/** A square greyscale source (white paints) as a picture: white on black. Null if it isn't square. */
fun greyPicture(grey: ByteArray): ImageBitmap? {
    val n = sqrt(grey.size.toDouble()).toInt()
    if (n <= 0 || n * n != grey.size) return null
    val argb = IntArray(n * n) { i -> val g = grey[i].toInt() and 0xFF; (0xFF shl 24) or (g shl 16) or (g shl 8) or g }
    return Bitmap.createBitmap(argb, n, n, Bitmap.Config.ARGB_8888).asImageBitmap()
}

/** [grey] the other way round: black paints, white doesn't. */
fun invertGrey(grey: ByteArray): ByteArray = ByteArray(grey.size) { i -> (255 - (grey[i].toInt() and 0xFF)).toByte() }

/** A picture as a source: its middle square at [side] × [side], by lightness (white paints). */
fun greyFrom(bitmap: Bitmap, side: Int = SOURCE_SIDE): ByteArray {
    val s = minOf(bitmap.width, bitmap.height)
    val square = Bitmap.createBitmap(bitmap, (bitmap.width - s) / 2, (bitmap.height - s) / 2, s, s)
    val scaled = Bitmap.createScaledBitmap(square, side, side, true)
    val px = IntArray(side * side)
    scaled.getPixels(px, 0, side, 0, 0, side, side)
    return ByteArray(px.size) { i ->
        val p = px[i]
        val luma = (0.2126f * ((p shr 16) and 0xFF) + 0.7152f * ((p shr 8) and 0xFF) + 0.0722f * (p and 0xFF)).toInt()
        luma.coerceIn(0, 255).toByte()
    }
}

/**
 * A source's editor, over the studio: its name with Cancel and Done, the picture, and below it
 * Import a photo, Source Library and Invert. Done gives the brush the picture.
 */
@Composable
fun SourceEditor(session: CanvasSession, kind: SourceKind, close: (Boolean) -> Unit) {
    val c = LocalPocketColors.current
    val grain = kind == SourceKind.GRAIN
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var working by remember { mutableStateOf(session.studioSourcePicture(kind).takeIf { it.isNotEmpty() } ?: session.studioSource(kind)) }
    var library by remember { mutableStateOf(false) }
    // Back: the source library gives the buttons back, then the editor goes as Cancel (the studio stays)
    InnerBack(true) { if (library) library = false else close(false) }
    val picture = remember(working) { greyPicture(working) }
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri: Uri? ->
        uri ?: return@rememberLauncherForActivityResult
        scope.launch {
            val read = withContext(Dispatchers.IO) {
                runCatching { uprightPicture { context.contentResolver.openInputStream(uri) }?.let { greyFrom(it) } }.getOrNull()
            }
            if (read != null) working = read
        }
    }
    val top = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
    BoxWithConstraints(Modifier.fillMaxSize().background(c.sheet).clickable(enabled = false) {}) {
        val side = maxWidth - 32.dp
        Row(Modifier.offset(16.dp, top + 4.dp).width(maxWidth - 32.dp).height(44.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(if (grain) tr("Grain Editor") else tr("Shape Editor"), Modifier.weight(1f), color = c.title, fontSize = 20.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1)
            Box(Modifier.height(40.dp).clip(CircleShape).background(c.capsule).clickable { close(false) }.padding(horizontal = 14.dp), contentAlignment = Alignment.Center) {
                Text(tr("Cancel"), color = c.title, fontSize = 15.sp, maxLines = 1)
            }
            Box(Modifier.width(9.dp))
            RoundButton(PcIcons.Tick, tr("Done"), size = PocketSize.StudioDone, fill = c.accent, tint = c.onAccent) {
                session.setStudioSource(kind, working)
                close(true)
            }
        }
        val pictureTop = top + 60.dp
        Box(Modifier.offset(16.dp, pictureTop).size(side).clip(SmoothCornerShape(16.dp)).background(Color.Black)) {
            picture?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
        }
        val below = pictureTop + side + 16.dp
        if (library) {
            val names = remember(grain) { studioSourceLibrary(grain) }
            LazyVerticalGrid(
                GridCells.Fixed(4), Modifier.offset(16.dp, below).width(side).height(maxHeight - below - 16.dp),
                horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                itemsIndexed(names) { i, name ->
                    val thumb by produceState<ImageBitmap?>(null, i) { value = withContext(Dispatchers.IO) { greyPicture(studioLibraryImage(grain, i.toUInt(), false)) } }
                    Box(
                        Modifier.size((side - 24.dp) / 4).clip(SmoothCornerShape(9.dp)).background(Color.Black).clickable {
                            working = studioLibraryImage(grain, i.toUInt(), true)
                            library = false
                        },
                    ) {
                        thumb?.let { Image(it, name, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
                    }
                }
            }
        } else {
            Row(Modifier.offset(16.dp, below).width(side), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for ((label, act) in listOf<Pair<String, () -> Unit>>(
                    tr("Import a photo") to { runCatching { photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }; Unit },
                    tr("Source Library") to { library = true },
                    tr("Invert") to { working = invertGrey(working) },
                )) {
                    Box(Modifier.weight(1f).height(40.dp).clip(CircleShape).background(c.capsule).clickable(onClick = act), contentAlignment = Alignment.Center) {
                        Text(label, color = c.title, fontSize = 14.sp, maxLines = 1)
                    }
                }
            }
        }
    }
}
