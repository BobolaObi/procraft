package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.canvas.uprightPicture
import io.github.artcraftandroid.procraft.message
import io.github.artcraftandroid.procraft.tr
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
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
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.LayerStats
import io.github.artcraftandroid.procraft.core.TimeLapseSettings
import io.github.artcraftandroid.procraft.ui.PcIcons
import java.io.File
import java.text.DateFormat
import java.util.Date
import java.util.Locale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Canvas information's pages, in the rail's order. */
enum class InfoPage(private val source: String) {
    About(message("About this artwork")),
    Dimensions(message("Dimensions")),
    Layers(message("Layers")),
    Profile(message("Color profile")),
    Video(message("Video settings")),
    Statistics(message("Statistics")),
    ;

    val label get() = tr(source)
}

/** Canvas information's sizes, as measured on the phone; tops are from the safe area's top (47 there). */
object InfoSize {
    // the rail of pages at the left
    val RailWidth = 68.dp
    val CellX = 8.dp
    val CellWidth = 52.dp
    val CellHeight = 53.dp
    val CellPitch = 56.2.dp
    val CellTop = (-1).dp
    val Chosen = 44.dp

    // the name, and Cancel and Done at the top right
    val TitleX = 88.dp
    val TitleTop = 10.dp
    val TitleHeight = 24.dp
    val DoneSize = 44.dp
    val DoneEnd = 24.dp
    val CancelWidth = 41.dp
    val CancelHeight = 40.dp
    val CancelTop = 2.dp
    val CancelGap = 13.dp
    val ImportPitch = 52.dp

    // the rows: cards 298 wide from x 80, rows 50 tall a point apart, cards 21 apart
    val RowsX = 80.dp
    val RowsEnd = 12.dp
    val RowsTop = 60.dp
    val Row = 50.dp
    val ProfileRow = 44.dp
    val Line = 1.dp
    val GroupGap = 21.dp
    val Corner = 20.dp
    val TextInset = 16.dp
    val ListRow = 49.dp
    val ListInset = 24.dp
    val ListHeaderTop = 136.dp

    // About: the photo, "Made by", the signature's line and the dates
    val PhotoTop = 90.dp
    val Photo = 96.dp
    val MadeByTop = 206.dp
    val SignatureTop = 251.dp
    val SignatureHeight = 90.dp
    val SignLineWidth = 228.dp
    val SignLineY = 61.dp
    val DatesTop = 377.dp
    val DateRow = 80.dp
}

/** The glyphs' sizes in the rail, as their boxes measure. */
private val INFO_GLYPHS = listOf(PcIcons.InfoAbout to 38.dp, PcIcons.InfoDimensions to 50.dp, PcIcons.InfoLayers to 36.dp, PcIcons.InfoProfile to 34.dp, PcIcons.InfoVideo to 56.dp, PcIcons.InfoStatistics to 36.dp)

/** The header's buttons' left edges on a [width]-wide screen: Import, Cancel and Done (216, 268 and 322 on 390). */
fun infoButtonsX(width: Dp): Triple<Dp, Dp, Dp> {
    val done = width - InfoSize.DoneEnd - InfoSize.DoneSize
    val cancel = done - InfoSize.CancelGap - InfoSize.CancelWidth
    return Triple(cancel - InfoSize.ImportPitch, cancel, done)
}

/** A rail cell's top: page [i]'s, under a [safeTop] safe area. */
fun infoCellTop(i: Int, safeTop: Dp): Dp = safeTop + InfoSize.CellTop + InfoSize.CellPitch * i

/** Each row's top, for cards of [groups] rows each, the first from [top]; rows [row] tall. */
fun infoRowTops(groups: List<Int>, top: Dp, row: Dp = InfoSize.Row): List<Dp> {
    val out = ArrayList<Dp>()
    var y = top
    for (n in groups) {
        repeat(n) { i ->
            out += y
            y += row + if (i < n - 1) InfoSize.Line else 0.dp
        }
        y += InfoSize.GroupGap
    }
    return out
}

/** What the pages of rows show of the artwork. */
data class InfoFacts(
    val width: Int,
    val height: Int,
    val dpi: Float,
    val layers: LayerStats,
    val strokes: Long,
    val trackedMs: Long,
    val fileBytes: Long,
    val videoSeconds: Long,
    /** The time-lapse's quality, resolution and codec, by name. */
    val video: List<String>,
    /** What the time-lapse's frames take on disk. */
    val videoBytes: Long = 0L,
)

/** A page's cards of rows (a name and its value), for the pages that are only rows. */
fun infoGroups(page: InfoPage, f: InfoFacts): List<List<Pair<String, String>>> = when (page) {
    InfoPage.Dimensions -> listOf(
        listOf(tr("Pixel width") to "${f.width}px", tr("Pixel height") to "${f.height}px"),
        listOf(tr("Physical width") to inchesText(f.width, f.dpi), tr("Physical height") to inchesText(f.height, f.dpi)),
        listOf("DPI" to dpiText(f.dpi)),
    )
    InfoPage.Layers -> listOf(
        listOf(tr("Maximum layers") to "${f.layers.maximum}"),
        listOf(tr("Layers used") to "${f.layers.used}", tr("Layers available") to "${(f.layers.maximum.toLong() - f.layers.used.toLong()).coerceAtLeast(0)}"),
        listOf(
            tr("Assisted layers") to "${f.layers.assisted}", tr("Clipping layers") to "${f.layers.clipping}",
            tr("Layer masks") to "${f.layers.masks}", tr("Layer groups") to "${f.layers.groups}",
        ),
    )
    InfoPage.Video -> listOf(
        listOf(
            tr("Video length") to lengthText(f.videoSeconds),
            tr("Video quality") to f.video.getOrElse(0) { tr("Good") },
            tr("Video resolution") to f.video.getOrElse(1) { "1080p" },
            tr("Video file size") to megabytesText(f.fileBytesOfVideo()),
            tr("Video codec") to f.video.getOrElse(2) { "H.264" },
        ),
    )
    InfoPage.Statistics -> listOf(
        listOf(tr("Total strokes made") to "${f.strokes}", tr("Tracked time") to trackedText(f.trackedMs), tr("Total file size") to megabytesText(f.fileBytes)),
    )
    InfoPage.About, InfoPage.Profile -> emptyList()
}

/** The time-lapse's own size on disk. */
private fun InfoFacts.fileBytesOfVideo(): Long = videoBytes

/** A side's length in inches at [dpi], to three places (15.515″). */
fun inchesText(px: Int, dpi: Float): String = String.format(Locale.ROOT, "%.3f″", px / dpi.coerceAtLeast(1f))

/** The resolution: whole (132), or to a tenth. */
fun dpiText(dpi: Float): String = if (dpi % 1f == 0f) "${dpi.toInt()}" else String.format(Locale.ROOT, "%.1f", dpi)

/** Time spent on the artwork: minutes (4m), with the hours before them once there are any (2h 5m). */
fun trackedText(ms: Long): String {
    val minutes = ms.coerceAtLeast(0) / 60_000L
    return if (minutes >= 60) "${minutes / 60}h ${minutes % 60}m" else "${minutes}m"
}

fun megabytesText(bytes: Long): String = tr("{0} MB", String.format("%.2f", bytes.coerceAtLeast(0) / 1_000_000.0))

fun lengthText(seconds: Long): String {
    val s = seconds.coerceAtLeast(0)
    return String.format(Locale.ROOT, "%02d:%02d:%02d", s / 3600, s / 60 % 60, s % 60)
}

/** The page's own colours: the light ones as measured, the dark ones the tablet's own page's. */
data class InfoColors(
    val page: Color,
    val rail: Color,
    val card: Color,
    val ink: Color,
    val railIdle: Color,
    val photo: Color,
    val photoGlyph: Color,
    val placeholder: Color,
    val signLine: Color,
    val signInk: Color,
    val button: Color,
)

val InfoLight = InfoColors(
    page = Color(0xFFF2F2F2), rail = Color(0xFFEAEAEA), card = Color(0xFFEAEAEA), ink = Color(0xFF393939),
    railIdle = Color(0xFF000000), photo = Color(0xFFB1B1B1), photoGlyph = Color(0xFFDADADA), placeholder = Color(0xFFBCBCBE),
    signLine = Color(0xFF9A9A9A), signInk = Color(0xFF646564), button = Color(0xFFFAFAFA),
)

val InfoDark = InfoColors(
    page = Color(0xFF1F1F1F), rail = Color(0xFF272727), card = Color(0xFF252525), ink = Color(0xFFC1C1C1),
    railIdle = Color(0xFFAAAAAA), photo = Color(0xFF303030), photoGlyph = Color(0xFF4E4E4E), placeholder = Color(0xFF605F63),
    signLine = Color(0xFF494949), signInk = Color(0xFF4E4E4E), button = Color(0xFF1A1A1A),
)

/**
 * Canvas information (Actions › Canvas), over the whole screen: the rail of six pages at the left,
 * the artwork's name and Cancel and Done at the top, and the page. Done keeps the name, the
 * author, the photo, the signature and the colour profile picked; Cancel drops them.
 */
@Composable
fun CanvasInfoPage(vm: PocketViewModel, session: CanvasSession) {
    val c = LocalPocketColors.current
    val k = if (c.light) InfoLight else InfoDark
    val dir = (vm.screen as? PocketScreen.Canvas)?.dir
    val info = remember { session.artworkInfo() }
    var page by remember { mutableStateOf(InfoPage.About) }
    var name by remember { mutableStateOf(session.name()) }
    var author by remember { mutableStateOf(info.author) }
    var profile by remember { mutableStateOf(session.profile()) }
    var photo by remember { mutableStateOf(dir?.let { File(it, "about/photo.jpg") }?.takeIf { it.exists() }?.let { f -> uprightPicture { f.inputStream() }?.asImageBitmap() }) }
    var newPhoto by remember { mutableStateOf<ByteArray?>(null) }
    val signature = remember { mutableStateListOf<List<Offset>>().apply { addAll(readSignature(dir)) } }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val pickPhoto = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        if (uri != null) {
            scope.launch {
                val bytes = withContext(Dispatchers.IO) { runCatching { context.contentResolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull() }
                // only a picture that reads takes the old one's place
                val shown = bytes?.let { uprightPicture(it)?.asImageBitmap() }
                if (bytes != null && shown != null) {
                    newPhoto = bytes
                    photo = shown
                }
            }
        }
    }
    val importProfile = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            scope.launch {
                val bytes = withContext(Dispatchers.IO) { runCatching { context.contentResolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull() }
                // a profile of the canvas's kind (RGB or CMYK) is picked to change to
                val named = bytes?.let { io.github.artcraftandroid.procraft.core.importProfile(it) }
                if (named != null && io.github.artcraftandroid.procraft.core.isCmykProfile(named) == session.isCmyk()) profile = named
            }
        }
    }
    fun close() {
        vm.canvasInfoOpen = false
    }
    BackHandler { close() }
    BoxWithConstraints(Modifier.fillMaxSize().background(k.page).pointerInput(Unit) { detectTapGestures { } }) {
        val safeTop = WindowInsets.safeDrawing.asPaddingValues().calculateTopPadding()
        // the rail of pages
        Box(Modifier.width(InfoSize.RailWidth).fillMaxHeight().background(k.rail))
        InfoPage.entries.forEachIndexed { i, p ->
            val chosen = p == page
            val (glyph, side) = INFO_GLYPHS[i]
            Box(
                Modifier.offset(InfoSize.CellX, infoCellTop(i, safeTop)).size(InfoSize.CellWidth, InfoSize.CellHeight).clickable { page = p },
                contentAlignment = Alignment.Center,
            ) {
                if (chosen) Box(Modifier.size(InfoSize.Chosen).clip(CircleShape).background(c.accent))
                Icon(glyph, p.label, Modifier.requiredSize(side), tint = if (chosen) c.onAccent else k.railIdle)
            }
        }
        // the name; Import (the colour profile page's) and Cancel in a white capsule, and Done
        val (importX, cancelX, doneX) = infoButtonsX(maxWidth)
        val capsuleX = if (page == InfoPage.Profile) importX else cancelX
        BasicTextField(
            name,
            { name = it.take(256) },
            singleLine = true,
            textStyle = TextStyle(color = k.ink, fontSize = 16.sp, fontWeight = FontWeight.Bold),
            cursorBrush = SolidColor(c.accent),
            modifier = Modifier.offset(InfoSize.TitleX, safeTop + InfoSize.TitleTop).width((capsuleX - InfoSize.TitleX - 8.dp).coerceAtLeast(40.dp)).height(InfoSize.TitleHeight),
        )
        Row(
            Modifier.offset(capsuleX, safeTop + InfoSize.CancelTop).height(InfoSize.CancelHeight).shadow(6.dp, CircleShape).clip(CircleShape).background(k.button),
            horizontalArrangement = Arrangement.spacedBy(cancelX - importX - InfoSize.CancelWidth), verticalAlignment = Alignment.CenterVertically,
        ) {
            if (page == InfoPage.Profile) {
                Box(Modifier.size(InfoSize.CancelWidth, InfoSize.CancelHeight).clickable { runCatching { importProfile.launch(arrayOf("*/*")) } }, contentAlignment = Alignment.Center) {
                    Icon(PcIcons.TabImport, tr("Import"), Modifier.size(24.dp), tint = if (c.light) Color.Black else k.ink)
                }
            }
            Box(Modifier.size(InfoSize.CancelWidth, InfoSize.CancelHeight).clickable { close() }, contentAlignment = Alignment.Center) {
                Icon(PcIcons.Cross, tr("Cancel"), Modifier.size(20.dp), tint = if (c.light) Color.Black else k.ink)
            }
        }
        Box(Modifier.offset(doneX, safeTop)) {
            RoundButton(PcIcons.Tick, tr("Done"), size = InfoSize.DoneSize, fill = c.accent, tint = c.onAccent) {
                vm.keepCanvasInfo(name, author, newPhoto, signature.map { s -> s.flatMap { listOf(it.x, it.y) } }, profile.takeIf { it != session.profile() })
                close()
            }
        }
        // the page
        val rowsWidth = maxWidth - InfoSize.RowsX - InfoSize.RowsEnd
        Column(
            Modifier.offset(InfoSize.RowsX, safeTop + InfoSize.RowsTop - 8.dp).width(rowsWidth).height(maxHeight - safeTop - InfoSize.RowsTop + 8.dp)
                .verticalScroll(rememberScrollState()).padding(top = 8.dp, bottom = 40.dp),
        ) {
            when (page) {
                InfoPage.About -> AboutPage(k, info.createdMs.toLong(), dir, photo, author, { author = it.take(256) }, {
                    runCatching { pickPhoto.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
                }, signature)
                InfoPage.Profile -> {
                    InfoRows(k, listOf(tr("Current color profile") to session.profile()), InfoSize.ProfileRow)
                    Text(tr("Available color profiles"), Modifier.padding(start = InfoSize.TextInset, top = InfoSize.ListHeaderTop - InfoSize.RowsTop - InfoSize.ProfileRow, bottom = 10.dp), color = k.ink, fontSize = 17.sp)
                    val names = if (session.isCmyk()) io.github.artcraftandroid.procraft.core.cmykProfiles() else io.github.artcraftandroid.procraft.core.colorProfiles()
                    ProfileList(k, c, names, profile.takeIf { it != session.profile() }) { profile = it }
                }
                else -> {
                    val facts = remember(page) { infoFacts(session, info, dir, vm.lapseFacts()) }
                    infoGroups(page, facts).forEachIndexed { i, group ->
                        if (i > 0) Spacer(Modifier.height(InfoSize.GroupGap))
                        InfoRows(k, group)
                    }
                }
            }
        }
    }
}

/** What the pages of rows show, read off [session] and the artwork's folder [dir]. */
private fun infoFacts(session: CanvasSession, info: io.github.artcraftandroid.procraft.core.ArtworkInfo, dir: String?, lapse: LapseFacts?): InfoFacts {
    val canvas = session.info()
    return InfoFacts(
        width = canvas.width.toInt(),
        height = canvas.height.toInt(),
        dpi = canvas.dpi,
        layers = session.layerStats(),
        strokes = info.strokes.toLong(),
        trackedMs = info.trackedMs.toLong(),
        fileBytes = dir?.let { File(it).walkTopDown().filter { f -> f.isFile }.sumOf { f -> f.length() } } ?: 0L,
        videoSeconds = lapse?.seconds ?: 0L,
        video = lapse?.names ?: io.github.artcraftandroid.procraft.core.timeLapseSettingNames(TimeLapseSettings(0u, 1u, false)),
        videoBytes = lapse?.bytes ?: 0L,
    )
}

/** A card of rows: each a name at the left and its value at the right, a point of the page between. */
@Composable
private fun InfoRows(k: InfoColors, rows: List<Pair<String, String>>, tall: Dp = InfoSize.Row) {
    Column(Modifier.fillMaxWidth().clip(SmoothCornerShape(InfoSize.Corner)).background(k.card)) {
        rows.forEachIndexed { i, (label, value) ->
            if (i > 0) Box(Modifier.fillMaxWidth().height(InfoSize.Line).background(k.page))
            Row(Modifier.fillMaxWidth().height(tall).padding(horizontal = InfoSize.TextInset), verticalAlignment = Alignment.CenterVertically) {
                Text(label, Modifier.weight(1f), color = k.ink, fontSize = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(value, Modifier.padding(start = 8.dp), color = k.ink, fontSize = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/** The profiles to change to, in a card; [picked] fills its row with the blue. */
@Composable
private fun ProfileList(k: InfoColors, c: PocketColors, names: List<String>, picked: String?, onPick: (String) -> Unit) {
    Column(Modifier.fillMaxWidth().clip(SmoothCornerShape(InfoSize.Corner)).background(k.card)) {
        names.forEachIndexed { i, name ->
            if (i > 0) Box(Modifier.fillMaxWidth().height(InfoSize.Line).background(k.page))
            val on = name == picked
            Box(
                Modifier.fillMaxWidth().height(InfoSize.ListRow - InfoSize.Line).background(if (on) c.accent else Color.Transparent).clickable { onPick(name) }
                    .padding(horizontal = InfoSize.ListInset),
                contentAlignment = Alignment.CenterStart,
            ) {
                Text(name, color = if (on) c.onAccent else k.ink, fontSize = 14.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}

/** About: the author's photo (tap for another), "Made by" and their name, a signature on a line, and the dates. */
@Composable
private fun AboutPage(
    k: InfoColors,
    createdMs: Long,
    dir: String?,
    photo: ImageBitmap?,
    author: String,
    onAuthor: (String) -> Unit,
    onPhoto: () -> Unit,
    signature: MutableList<List<Offset>>,
) {
    val top = InfoSize.RowsTop
    Box(Modifier.fillMaxWidth().height(InfoSize.DatesTop - top)) {
        Box(
            Modifier.align(Alignment.TopCenter).offset(y = InfoSize.PhotoTop - top).size(InfoSize.Photo).clip(CircleShape).background(k.photo).clickable(onClick = onPhoto),
            contentAlignment = Alignment.Center,
        ) {
            if (photo != null) {
                Image(photo, tr("Author photo"), Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            } else {
                Icon(PcIcons.Person, tr("Import Author Photo"), Modifier.size(52.dp), tint = k.photoGlyph)
            }
        }
        Row(Modifier.align(Alignment.TopCenter).offset(y = InfoSize.MadeByTop - top), verticalAlignment = Alignment.CenterVertically) {
            Text(tr("Made by") + " ", color = k.ink, fontSize = 21.sp)
            Box {
                if (author.isEmpty()) Text(tr("Name"), color = k.placeholder, fontSize = 21.sp)
                BasicTextField(
                    author,
                    onAuthor,
                    singleLine = true,
                    textStyle = TextStyle(color = k.ink, fontSize = 21.sp),
                    cursorBrush = SolidColor(k.ink),
                    modifier = Modifier.width(if (author.isEmpty()) 60.dp else (author.length * 12 + 16).coerceAtMost(200).dp),
                )
            }
        }
        // the signature, drawn with a finger over the dashed line
        BoxWithConstraints(Modifier.offset(y = InfoSize.SignatureTop - top).fillMaxWidth().height(InfoSize.SignatureHeight)) {
            // the line widens on a wider phone, its margins kept
            val signLine = stretched(InfoSize.SignLineWidth, LocalWidthExtra.current)
            Canvas(
                Modifier.fillMaxSize().pointerInput(Unit) {
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        down.consume()
                        val line = mutableListOf(Offset(down.position.x / size.width, down.position.y / size.height))
                        signature.add(line.toList())
                        while (true) {
                            val ch = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                            if (!ch.pressed) break
                            line.add(Offset(ch.position.x / size.width, ch.position.y / size.height))
                            signature[signature.size - 1] = line.toList()
                            ch.consume()
                        }
                    }
                },
            ) {
                val y = InfoSize.SignLineY.toPx()
                val from = (size.width - signLine.toPx()) / 2f
                drawLine(
                    k.signLine, Offset(from, y), Offset(from + signLine.toPx(), y), 1.dp.toPx(),
                    pathEffect = PathEffect.dashPathEffect(floatArrayOf(2.dp.toPx(), 2.dp.toPx())),
                )
                for (stroke in signature) {
                    val path = Path()
                    stroke.forEachIndexed { i, p -> if (i == 0) path.moveTo(p.x * size.width, p.y * size.height) else path.lineTo(p.x * size.width, p.y * size.height) }
                    drawPath(path, k.ink, style = Stroke(2.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
                }
            }
            val lineStart = (maxWidth - signLine) / 2
            Text(tr("Sign here"), Modifier.offset(x = lineStart + 2.dp, y = InfoSize.SignLineY + 6.dp), color = k.signInk, fontSize = 11.sp)
            Box(
                Modifier.offset(x = lineStart + signLine - 17.dp, y = InfoSize.SignLineY - 18.dp).size(15.dp).clip(CircleShape).background(k.ink).clickable { signature.clear() },
                contentAlignment = Alignment.Center,
            ) {
                Icon(PcIcons.Cross, tr("Clear the signature"), Modifier.size(9.dp), tint = k.page)
            }
        }
    }
    val modified = dir?.let { File(it, "artwork.json").lastModified() }?.takeIf { it > 0 }
    val created = createdMs.takeIf { it > 0 } ?: modified
    DateRow(k, tr("Date created"), created?.let(::dateText) ?: "—")
    DateRow(k, tr("Date modified"), (modified ?: created)?.let(::dateText) ?: "—")
}

/** A date's row: its name over it, no card. */
@Composable
private fun DateRow(k: InfoColors, label: String, value: String) {
    Column(Modifier.fillMaxWidth().height(InfoSize.DateRow).padding(horizontal = InfoSize.TextInset)) {
        Spacer(Modifier.height(10.dp))
        Text(label, color = k.ink, fontSize = 17.sp, maxLines = 1)
        Spacer(Modifier.height(19.dp))
        Text(value, color = k.ink, fontSize = 17.sp, maxLines = 1)
    }
}

/** A date as the page shows it: December 7, 2026 at 10:33 AM. */
fun dateText(ms: Long, locale: Locale = Locale.getDefault()): String =
    DateFormat.getDateInstance(DateFormat.LONG, locale).format(Date(ms)) + " at " + DateFormat.getTimeInstance(DateFormat.SHORT, locale).format(Date(ms))

/** The signature kept with the artwork in [dir]: strokes of points across its box, 0..1. */
private fun readSignature(dir: String?): List<List<Offset>> =
    dir?.let { runCatching { io.github.artcraftandroid.procraft.core.readSignature(it) }.getOrNull() }.orEmpty()
        .map { pts -> List(pts.size / 2) { j -> Offset(pts[j * 2], pts[j * 2 + 1]) } }
