package io.github.artcraftandroid.procraftpocket

import android.app.Application
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ColorSpace
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.Palettes
import io.github.artcraftandroid.procraft.gallery.PALETTE_SLOTS
import io.github.artcraftandroid.procraft.gallery.Palette
import io.github.artcraftandroid.procraft.gallery.paletteArgb
import io.github.artcraftandroid.procraft.gallery.paletteSampleSize
import io.github.artcraftandroid.procraft.ui.PcIcons
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * The palettes, kept by the shared core in the app's files, each change written at once; the
 * active one is checked. [say] tells what couldn't be done in the message bar.
 */
class PocketPaletteStore(private val scope: CoroutineScope, private val app: Application, private val say: (String, String) -> Unit) {
    private val store = Palettes.open(File(app.filesDir, "palettes.json").path)

    var palettes by mutableStateOf<List<Palette>>(emptyList())
        private set

    /** The active palette: checked, and where Create new and the like go. */
    var active by mutableIntStateOf(0)
        private set

    /** Shown as Cards (else Compact, as the phone starts). */
    var cards by mutableStateOf(false)

    /** A palette just added, for the list to bring into view once. */
    var added by mutableStateOf<Int?>(null)

    init {
        refresh()
    }

    private fun refresh() {
        palettes = store.list().map { p -> Palette(p.name, List(PALETTE_SLOTS) { i -> p.colors.getOrNull(i)?.toInt() }) }
        active = store.defaultPalette().toInt()
        if (store.takeFailure() != null) say("Palettes", "couldn't be kept")
    }

    /** Create new palette: an empty one named Untitled at the top of the list, made active. */
    fun createNew() {
        store.add()
        store.rename((store.list().size - 1).toUInt(), NEW_PALETTE_NAME)
        madeFirst()
    }

    fun restoreExamples() {
        store.restoreExamples()
        refresh()
    }

    fun makeActive(i: Int) {
        store.chooseDefault(i.toUInt())
        refresh()
    }

    fun duplicate(i: Int) {
        store.duplicate(i.toUInt())
        refresh()
    }

    fun delete(i: Int) {
        store.delete(i.toUInt())
        refresh()
    }

    /** Puts 0xRRGGBB in palette [i]'s [slot], or empties it when null. */
    fun setSwatch(i: Int, slot: Int, rgb: Int?) {
        store.setSwatch(i.toUInt(), slot.toUInt(), rgb?.toUInt())
        refresh()
    }

    /** New from file: a palette file (ours, or another program's swatches) as a new palette. */
    fun importFile(uri: Uri) = scope.launch {
        val read = withContext(Dispatchers.IO) {
            runCatching {
                val bytes = app.contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: return@runCatching false
                store.importFile(bytes, fileName(app, uri))
            }.getOrNull() == true
        }
        if (read) madeFirst() else say("Palette", "this file isn't one")
    }

    /** New from photos: a palette of the picture's main colours. */
    fun fromPicture(uri: Uri) = scope.launch {
        val read = withContext(Dispatchers.IO) {
            runCatching {
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                app.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, bounds) }
                val options = BitmapFactory.Options().apply {
                    inSampleSize = paletteSampleSize(bounds.outWidth, bounds.outHeight)
                    inPreferredConfig = Bitmap.Config.ARGB_8888
                    inPreferredColorSpace = ColorSpace.get(ColorSpace.Named.SRGB)
                }
                val bitmap = app.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, options) } ?: return@runCatching false
                try {
                    store.addFromArgb(paletteArgb(bitmap))
                } finally {
                    bitmap.recycle()
                }
            }.getOrNull() == true
        }
        if (read) madeFirst() else say("Palette", "this picture can't be read")
    }

    /** Create palette from camera: a palette of the photo's main colours. */
    fun fromPhoto(bitmap: Bitmap) = scope.launch {
        val read = withContext(Dispatchers.IO) { runCatching { store.addFromArgb(paletteArgb(bitmap)) }.getOrNull() == true }
        if (read) madeFirst() else say("Palette", "this photo has no colours")
    }

    /** Palette [i] as a swatches file, handed to the app the user picks. */
    fun share(context: Context, i: Int) = scope.launch {
        val name = palettes.getOrNull(i)?.name ?: return@launch
        val file = withContext(Dispatchers.IO) {
            runCatching {
                val bytes = store.swatchesFile(i.toUInt()) ?: return@runCatching null
                File(freshShareFolder(context, "palette"), shareFileName(name, "swatches")).also { it.writeBytes(bytes) }
            }.getOrNull()
        }
        if (file != null) shareFiles(context, listOf(file)) else say("Palette", "couldn't be shared")
    }

    /** A palette just added (at the end) moves to the top, becomes active, and the list brings it into view. */
    private fun madeFirst() {
        store.movePalette((store.list().size - 1).toUInt(), NEW_PALETTE_PLACE.toUInt())
        store.chooseDefault(NEW_PALETTE_PLACE.toUInt())
        added = NEW_PALETTE_PLACE
        refresh()
    }
}

/** Where a new palette goes in the list: the top. */
const val NEW_PALETTE_PLACE = 0

/** What a new palette is called. */
const val NEW_PALETTE_NAME = "Untitled"

/** A file name for [name] (letters, digits, spaces, _ and - kept) with [extension]. */
fun shareFileName(name: String, extension: String): String = name.filter { it.isLetterOrDigit() || it in " _-" }.trim().ifEmpty { "Untitled" } + "." + extension

private fun fileName(context: Context, uri: Uri): String? = runCatching {
    context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
}.getOrNull()

/** The Palettes page's sizes, as measured on the phone: from the sheet's top-left (the sheet 8 in from the screen's left). */
object PaletteSize {
    /** The sheet's top on an 844-pt screen: its grabber at 392. */
    val SheetTop = 392.dp

    /** The sheet's grabber, over this page. */
    val Grabber = 25.dp

    val TitleTop = 19.dp
    val ButtonsTop = 19.dp
    val Button = 39.dp
    val CameraX = 274.dp
    val AddX = 324.dp

    /** Compact | Cards: a track 358 × 34.4 at (8, 67.3); the chosen one a capsule 2 in. */
    val ModesX = 8.dp
    val ModesTop = 67.3.dp
    val ModesWidth = 358.dp
    val ModesHeight = 34.4.dp
    val ModesInset = 2.dp

    /** The list: cards 358 wide at x 8 from 109.5, 151 tall, 159.5 apart. */
    val ListTop = 109.5.dp
    val CardX = 8.dp
    val CardWidth = 358.dp
    val CardHeight = 151.dp
    val CardPitch = 159.5.dp
    val CardCorner = 16.dp
    val Rim = 1.dp

    /** A card's header: the check (14.4 across) centred 18.5 in, 21 down; the name from 34.3 (12.3 unchecked), baseline 25.5; the dots centred 335.3 in. */
    val Check = 14.4.dp
    val CheckCentreX = 18.5.dp
    val HeaderCentreY = 21.dp
    val NameX = 34.3.dp
    val NameXUnchecked = 12.3.dp
    val NameBaseline = 25.5.dp
    val NameSize = 14f
    val DotsCentreX = 335.3.dp
    val Dot = 3.3.dp
    val DotPitch = 6.7.dp
    val DotsTouch = 36.dp

    /** The grid: 10 × 3 cells 34.3 across, 35 apart, 4 in and 42.5 down, corners 12. */
    val GridX = 4.dp
    val GridTop = 42.5.dp
    val Cell = 34.3.dp
    val CellPitch = 35.dp
    val GridCorner = 12.dp
    const val COLUMNS = 10
    const val ROWS = 3

    /** Cards (not measured): 5 columns of larger swatches. */
    const val CARD_COLUMNS = 5
}

/** A compact grid's cells across a card [extra] wider than measured: they share the extra width, their height kept. */
fun paletteCellWidth(extra: Dp = 0.dp): Dp = PaletteSize.Cell + extra / PaletteSize.COLUMNS

/** A compact grid's column pitch on a card [extra] wider than measured. */
fun paletteCellPitchX(extra: Dp = 0.dp): Dp = PaletteSize.CellPitch + extra / PaletteSize.COLUMNS

/** A compact grid's cell [slot] from the card's top-left (the card [extra] wider than measured). */
fun paletteCell(slot: Int, extra: Dp = 0.dp): Pair<Dp, Dp> {
    val s = PaletteSize
    return s.GridX + paletteCellPitchX(extra) * (slot % s.COLUMNS) to s.GridTop + s.CellPitch * (slot / s.COLUMNS)
}

/** The grid's width and height: the cells and the lines between them (the card [extra] wider than measured). */
fun paletteGridSize(extra: Dp = 0.dp): Pair<Dp, Dp> {
    val s = PaletteSize
    return paletteCellPitchX(extra) * (s.COLUMNS - 1) + paletteCellWidth(extra) to s.CellPitch * (s.ROWS - 1) + s.Cell
}

/** Where a held swatch's menu (Clear swatch) opens: under the cell, 40 in from its left, on the screen. */
fun swatchMenuOrigin(cell: Anchor, screenWidth: Dp): Pair<Dp, Dp> =
    (cell.left + 40.dp).coerceAtMost(screenWidth - MenuSize.Margin - MenuSize.GlassWidth).coerceAtLeast(MenuSize.Margin) to cell.bottom

/** The Palettes page's colours: light as measured; dark from the panel's own. */
private data class PaletteColors(val card: Color, val rim: Color, val empty: Color, val line: Color, val name: Color, val dots: Color, val modes: Color, val check: Color)

@Composable
private fun paletteColors(): PaletteColors {
    val c = LocalPocketColors.current
    return if (c.light) {
        PaletteColors(Color(0xFFE5E5E5), Color(0xFFC6C6C6), Color(0xFFCDCDCD), Color(0xFFE3E3E3), Color(0xFF222222), Color(0xFF555655), Color(0xFFEBEBEB), c.accent)
    } else {
        PaletteColors(c.row, c.layerRow, c.thumb.copy(alpha = 0.25f), c.coloursSheet, c.title, c.glyph, c.row, c.accent)
    }
}

/**
 * The Palettes page under the sheet's grabber: its title with camera and Add, Compact or Cards,
 * then the palettes, the active one checked. A tap on a swatch paints with it; on an empty one,
 * keeps the colour in use there; holding a swatch offers to clear it.
 */
@Composable
fun PalettesPage(vm: PocketViewModel, modifier: Modifier) {
    val c = LocalPocketColors.current
    val k = paletteColors()
    val s = PaletteSize
    val store = vm.palettes
    val screenHeight = LocalConfiguration.current.screenHeightDp.dp
    val density = LocalDensity.current
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.TakePicturePreview()) { b -> b?.let { store.fromPhoto(it) } }
    val photos = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { u -> u?.let { store.fromPicture(it) } }
    val file = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { u -> u?.let { store.importFile(it) } }
    val scroll = rememberScrollState()
    LaunchedEffect(store.added) {
        store.added?.let { i ->
            scroll.animateScrollTo(with(density) { (s.CardPitch * i).roundToPx() })
            store.added = null
        }
    }
    // laid out from the sheet's top (the grabber's 25 pt above this page)
    val top = -s.Grabber
    Box(modifier.fillMaxWidth()) {
        Text(
            "Palettes", Modifier.offset(PocketSize.SheetTitleX - PocketSize.SheetInset, top + s.TitleTop), color = c.title,
            fontSize = PocketSize.SheetTitleSize.value.sp, fontWeight = FontWeight.Bold, maxLines = 1,
        )
        val addAt = remember { AnchorBox() }
        // the buttons keep to the right edge on a wider phone
        val extra = LocalWidthExtra.current
        Box(Modifier.offset(stretched(s.CameraX, extra), top + s.ButtonsTop)) {
            RoundButton(PcIcons.MenuCamera, "Create palette from camera", size = s.Button, fill = c.glass) { runCatching { camera.launch(null) } }
        }
        Box(Modifier.offset(stretched(s.AddX, extra), top + s.ButtonsTop).anchored(addAt, density)) {
            RoundButton(PcIcons.Add, "Add palette", size = s.Button, fill = c.glass) {
                val at = addAt.at ?: return@RoundButton
                vm.menu = glassMenu(
                    listOf(
                        listOf(
                            MenuItem("Create new palette", PcIcons.ModePalettes) { store.createNew() },
                            MenuItem("New from file", PcIcons.MenuFolder) { runCatching { file.launch(arrayOf("*/*")) } },
                            MenuItem("New from photos", PcIcons.MenuPhoto) {
                                runCatching { photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
                            },
                        ),
                        listOf(MenuItem("Restore example palettes", PcIcons.MenuRestore) { store.restoreExamples() }),
                    ),
                    at, screenHeight,
                )
            }
        }
        PaletteModes(store.cards, Modifier.offset(s.ModesX, top + s.ModesTop), k) { store.cards = it }
        Column(Modifier.padding(top = s.ListTop - s.Grabber).fillMaxSize().clipToBounds().verticalScroll(scroll).padding(bottom = 12.dp)) {
            store.palettes.forEachIndexed { i, p ->
                PaletteCard(vm, i, p, i == store.active, store.cards, k, screenHeight)
                Spacer(Modifier.height(s.CardPitch - s.CardHeight))
            }
        }
    }
}

/** Compact | Cards: a grey track, the chosen one a blue capsule with white words. */
@Composable
private fun PaletteModes(cards: Boolean, modifier: Modifier, k: PaletteColors, onChoose: (Boolean) -> Unit) {
    val c = LocalPocketColors.current
    val s = PaletteSize
    Row(modifier.size(stretched(s.ModesWidth, LocalWidthExtra.current), s.ModesHeight).clip(CircleShape).background(k.modes).padding(s.ModesInset)) {
        for ((i, pair) in listOf("Compact" to PcIcons.CardCompact, "Cards" to PcIcons.CardStack).withIndex()) {
            val on = (i == 1) == cards
            Row(
                Modifier.weight(1f).fillMaxSize().clip(CircleShape).background(if (on) c.accent else Color.Transparent).clickable { onChoose(i == 1) },
                horizontalArrangement = androidx.compose.foundation.layout.Arrangement.Center, verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(pair.second, null, Modifier.size(22.dp), tint = if (on) c.onAccent else c.title)
                Spacer(Modifier.width(8.dp))
                Text(pair.first, color = if (on) c.onAccent else c.title, fontSize = 15.sp, fontWeight = if (on) FontWeight.SemiBold else FontWeight.Normal)
            }
        }
    }
}

/** A palette's card: the check when active, its name and "…", then its swatches. */
@Composable
private fun PaletteCard(vm: PocketViewModel, i: Int, p: Palette, active: Boolean, cards: Boolean, k: PaletteColors, screenHeight: Dp) {
    val s = PaletteSize
    val store = vm.palettes
    val context = LocalContext.current
    val density = LocalDensity.current
    val shape = RoundedCornerShape(s.CardCorner)
    val extra = LocalWidthExtra.current
    val (gridWidth, gridHeight) = paletteGridSize(extra)
    val tall = if (cards) s.GridTop + cardsGridHeight() + 5.5.dp else s.CardHeight
    val dotsAt = remember { AnchorBox() }
    Box(Modifier.padding(start = s.CardX).size(stretched(s.CardWidth, extra), tall).clip(shape).background(k.card).border(s.Rim, k.rim, shape)) {
        if (active) {
            Box(
                Modifier.offset(s.CheckCentreX - s.Check / 2, s.HeaderCentreY - s.Check / 2).size(s.Check).clip(CircleShape).background(k.check),
                contentAlignment = Alignment.Center,
            ) {
                Icon(PcIcons.Tick, null, Modifier.size(10.dp), tint = Color.White)
            }
        }
        Text(
            p.name, Modifier.offset(if (active) s.NameX else s.NameXUnchecked, s.NameBaseline - 14.dp).width(stretched(260.dp, extra)), color = k.name,
            fontSize = s.NameSize.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
        // "…": a 36 × 40 touch round its dots; its menu opens 3.3 under their middle, or 5.5 over it
        Canvas(
            Modifier.offset(stretched(s.DotsCentreX, extra) - s.DotsTouch / 2, s.HeaderCentreY - 20.dp).size(s.DotsTouch, 40.dp).anchored(dotsAt, density).pointerInput(i, active) {
                detectTapGestures {
                    val b = dotsAt.at ?: return@detectTapGestures
                    vm.menu = glassMenu(paletteMenu(vm, context, i, active), dotsAnchor(b), screenHeight)
                }
            },
        ) {
            val r = s.Dot.toPx() / 2
            for (d in -1..1) drawCircle(k.dots, r, Offset(size.width / 2 + d * s.DotPitch.toPx(), size.height / 2))
        }
        if (cards) {
            CardsGrid(vm, i, p, k, Modifier.offset(s.GridX, s.GridTop), extra)
        } else {
            CompactGrid(vm, i, p, k, Modifier.offset(s.GridX, s.GridTop).size(gridWidth, gridHeight), extra)
        }
    }
}

/** The "…" menu: Set as active (unless it is), Duplicate, Share | Delete, which asks first. */
private fun paletteMenu(vm: PocketViewModel, context: Context, i: Int, active: Boolean): List<List<MenuItem>> {
    val store = vm.palettes
    val first = buildList {
        if (!active) add(MenuItem("Set as active", PcIcons.MenuCheckCircle) { store.makeActive(i) })
        add(MenuItem("Duplicate", PcIcons.MenuDuplicate) { store.duplicate(i) })
        add(MenuItem("Share", PcIcons.MenuShare) { store.share(context, i) })
    }
    val delete = MenuItem("Delete", PcIcons.MenuTrash, danger = true) {
        vm.alert = AlertShown("Delete Palette", "Do you want to delete this palette? You can't undo this.", "Delete") { store.delete(i) }
    }
    return listOf(first, listOf(delete))
}

/** The compact grid: 10 × 3 cells, empty ones grey between thin lines; filled ones touching. */
@Composable
private fun CompactGrid(vm: PocketViewModel, i: Int, p: Palette, k: PaletteColors, modifier: Modifier, extra: Dp) {
    val s = PaletteSize
    val density = LocalDensity.current
    val screenWidth = LocalConfiguration.current.screenWidthDp.dp
    val gridAt = remember { AnchorBox() }
    Canvas(
        modifier.clip(RoundedCornerShape(s.GridCorner)).anchored(gridAt, density).pointerInput(i, p) {
            fun slotAt(o: Offset): Int? {
                val pitch = s.CellPitch.toPx()
                val col = (o.x / paletteCellPitchX(extra).toPx()).toInt()
                val row = (o.y / pitch).toInt()
                return if (col in 0 until s.COLUMNS && row in 0 until s.ROWS) row * s.COLUMNS + col else null
            }
            detectTapGestures(
                onTap = { o ->
                    val slot = slotAt(o) ?: return@detectTapGestures
                    val rgb = p.colors[slot]
                    if (rgb != null) vm.useColour(rgb) else vm.session?.let { ss -> vm.palettes.setSwatch(i, slot, rgbOf(ss.color())) }
                },
                onLongPress = { o ->
                    val slot = slotAt(o) ?: return@detectTapGestures
                    if (p.colors[slot] == null) return@detectTapGestures
                    val grid = gridAt.at ?: return@detectTapGestures
                    val (x, y) = paletteCell(slot, extra)
                    val cell = Anchor(grid.left + x - s.GridX, grid.top + y - s.GridTop, grid.left + x - s.GridX + paletteCellWidth(extra), grid.top + y - s.GridTop + s.Cell)
                    val (mx, my) = swatchMenuOrigin(cell, screenWidth)
                    vm.menu = MenuShown(listOf(listOf(MenuItem("Clear swatch", PcIcons.MenuTrash, danger = true) { vm.palettes.setSwatch(i, slot, null) })), mx, my)
                },
            )
        },
    ) {
        drawRect(k.line)
        val cell = s.Cell.toPx()
        val pitch = s.CellPitch.toPx()
        val cellX = paletteCellWidth(extra).toPx()
        val pitchX = paletteCellPitchX(extra).toPx()
        for (slot in 0 until s.COLUMNS * s.ROWS) {
            val col = slot % s.COLUMNS
            val row = slot / s.COLUMNS
            val rgb = p.colors[slot]
            val o = Offset(col * pitchX, row * pitch)
            if (rgb != null) {
                // a filled swatch reaches over the line to its right and below, so colours touch
                drawRect(rgbColour(rgb), o, Size(if (col < s.COLUMNS - 1) pitchX else cellX, if (row < s.ROWS - 1) pitch else cell))
            } else {
                drawRect(k.empty, o, Size(cellX, cell))
            }
        }
    }
}

/** Cards (not measured on the phone): 5 columns of rounded swatches 66 across. */
@Composable
private fun CardsGrid(vm: PocketViewModel, i: Int, p: Palette, k: PaletteColors, modifier: Modifier, extra: Dp) {
    Column(modifier, verticalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(CARDS_GAP)) {
        for (row in 0 until PALETTE_SLOTS / PaletteSize.CARD_COLUMNS) {
            Row(horizontalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(CARDS_GAP)) {
                for (col in 0 until PaletteSize.CARD_COLUMNS) {
                    val slot = row * PaletteSize.CARD_COLUMNS + col
                    val rgb = p.colors[slot]
                    Box(
                        Modifier.size(CARDS_CELL + extra / PaletteSize.CARD_COLUMNS, CARDS_CELL).clip(RoundedCornerShape(10.dp)).background(rgb?.let { rgbColour(it) } ?: k.empty).pointerInput(i, slot, rgb) {
                            detectTapGestures(
                                onTap = { if (rgb != null) vm.useColour(rgb) else vm.session?.let { ss -> vm.palettes.setSwatch(i, slot, rgbOf(ss.color())) } },
                                onLongPress = { if (rgb != null) vm.palettes.setSwatch(i, slot, null) },
                            )
                        },
                    )
                }
            }
        }
    }
}

private val CARDS_CELL = 66.dp
private val CARDS_GAP = 4.dp

/** The Cards grid's height: six rows of [CARDS_CELL]. */
private fun cardsGridHeight(): Dp = CARDS_CELL * 6 + CARDS_GAP * 5

/** What a palette's "…" menu opens from: its touch's width, 5.5 over and 4.3 under its dots' middle. */
fun dotsAnchor(touch: Anchor): Anchor = Anchor(touch.left, touch.centreY - 5.5.dp, touch.right, touch.centreY + 4.3.dp)
