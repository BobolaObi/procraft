package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.tr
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
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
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
import io.github.artcraftandroid.procraft.core.colourName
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

    /** The palette whose name was tapped to rename it: the sheet stands at its full height meanwhile. */
    var renaming by mutableStateOf<Int?>(null)

    init {
        refresh()
    }

    private fun refresh() {
        palettes = store.list().map { p -> Palette(p.name, List(PALETTE_SLOTS) { i -> p.colors.getOrNull(i)?.toInt() }) }
        active = store.defaultPalette().toInt()
        if (store.takeFailure() != null) say(tr("Palettes"), tr("couldn't be kept"))
    }

    /** What to tell, once, of palettes that couldn't be read as the app started. */
    fun takeUnread(): String? = store.takeUnread()

    /** Create new palette: an empty one named Untitled at the top of the list, made active. */
    fun createNew() {
        store.add()
        store.rename((store.list().size - 1).toUInt(), NEW_PALETTE_NAME)
        madeFirst()
    }

    /** Palette [i] named [name] as typed (a blank name keeps the old one); the renaming ends. */
    fun rename(i: Int, name: String) {
        renaming = null
        val n = name.trim()
        if (n.isEmpty() || i !in palettes.indices) return
        store.rename(i.toUInt(), n)
        refresh()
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

    /**
     * [change] done to the palette that stood [i]th as [was] when it was asked for (from a menu, a
     * question, a name being typed), where it stands now: a palette read from a file or a photo
     * meanwhile joins at the top and moves every other down one. Nothing if it is there no more.
     */
    fun onPalette(i: Int, was: Palette?, change: (Int) -> Unit) {
        paletteNow(palettes, i, was)?.let(change)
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
        if (read) madeFirst() else say(tr("Palette"), tr("this file isn't one"))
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
        if (read) madeFirst() else say(tr("Palette"), tr("this picture can't be read"))
    }

    /** Create palette from camera: a palette of the photo's main colours. */
    fun fromPhoto(bitmap: Bitmap) = scope.launch {
        val read = withContext(Dispatchers.IO) { runCatching { store.addFromArgb(paletteArgb(bitmap)) }.getOrNull() == true }
        if (read) madeFirst() else say(tr("Palette"), tr("this photo has no colours"))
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
        if (file != null) shareFiles(context, listOf(file)) else say(tr("Palette"), tr("couldn't be shared"))
    }

    /** A palette just added (at the end) moves to the top, becomes active, and the list brings it into view. */
    private fun madeFirst() {
        store.movePalette((store.list().size - 1).toUInt(), NEW_PALETTE_PLACE.toUInt())
        store.chooseDefault(NEW_PALETTE_PLACE.toUInt())
        added = NEW_PALETTE_PLACE
        // the palette whose name is being typed moved down with the others
        renaming = renaming?.plus(1)
        refresh()
    }
}

/** Where a new palette goes in the list: the top. */
const val NEW_PALETTE_PLACE = 0

/** Where the palette that stood [i]th as [was] stands in [palettes] now; none if it is there no more. */
fun paletteNow(palettes: List<Palette>, i: Int, was: Palette?): Int? = when {
    was == null -> null
    palettes.getOrNull(i) == was -> i
    else -> palettes.indexOf(was).takeIf { it >= 0 }
}

/** What a new palette is called. */
val NEW_PALETTE_NAME get() = tr("Untitled")

/** A file name for [name] (letters, digits, spaces, _ and - kept) with [extension]. */
fun shareFileName(name: String, extension: String): String = name.filter { it.isLetterOrDigit() || it in " _-" }.trim().ifEmpty { tr("Untitled") } + "." + extension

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

    /**
     * Cards: under the header (41.6), the palette's colours as squares 116.7 across in 3 columns
     * from 3.7 in, touching, 3.7 above the card's foot; each with its colour's name (14) 8.6 in, on a
     * baseline 11.3 over its foot (a long one in two lines, upward); the card's rim 0.3.
     */
    const val CARD_COLUMNS = 3
    val CardsX = 3.7.dp
    val CardsTop = 41.6.dp
    val CardsCell = 116.7.dp
    val CardsFoot = 3.7.dp
    val CardsNameX = 8.6.dp
    val CardsNameBaseline = 11.3.dp
    val CardsRim = 0.3.dp
}

/** The slots Cards shows: the palette's filled ones, in order. */
fun cardsSlots(colors: List<Int?>): List<Int> = colors.indices.filter { colors[it] != null }

/** Cards' rows for [count] colours (one for an empty palette). */
fun cardsRows(count: Int): Int = maxOf(1, (count + PaletteSize.CARD_COLUMNS - 1) / PaletteSize.CARD_COLUMNS)

/** A Cards square's side on a card [extra] wider than measured: the three share the width. */
fun cardsCell(extra: Dp = 0.dp): Dp = PaletteSize.CardsCell + extra / PaletteSize.CARD_COLUMNS

/** A palette card's height in Cards with [count] colours. */
fun cardsCardHeight(count: Int, extra: Dp = 0.dp): Dp = PaletteSize.CardsTop + cardsCell(extra) * cardsRows(count) + PaletteSize.CardsFoot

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

/** The Palettes page's colours: light as measured; dark as measured where seen (Cards, p2cards), else from the panel's own. */
internal data class PaletteColors(
    val card: Color, val rim: Color, val empty: Color, val line: Color, val name: Color, val dots: Color, val modes: Color, val check: Color,
    val cardsCard: Color = card, val modesInk: Color = name, val placeholder: Color = name.copy(alpha = 0.2f),
)

/**
 * The dark Palettes page as measured: the Cards view's cards #4C4C4B-#4D4D4C, names bold #C4C4C4,
 * the default's check a #0090FD disc, "…" #A9A9A9; Compact | Cards on a #474747-#4E4E4D track, the
 * other segment's words #C4C4C4; a name being typed again shows the old one as a very dim
 * placeholder (#353536 on the #2A2A2B header).
 */
object PaletteDark {
    val CardsCard = Color(0xFF4C4C4C)
    val Name = Color(0xFFC4C4C4)
    val Check = Color(0xFF0090FD)
    val Dots = Color(0xFFA9A9A9)
    val Modes = Color(0xFF4A4A4A)
    val ModesInk = Color(0xFFC4C4C4)
    val Placeholder = Color(0xFF353536)
}

@Composable
private fun paletteColors(): PaletteColors {
    val c = LocalPocketColors.current
    return if (c.light) {
        // the placeholder as faint over the light header as the dark one's over its own
        PaletteColors(Color(0xFFE5E5E5), Color(0xFFC6C6C6), Color(0xFFCDCDCD), Color(0xFFE3E3E3), Color(0xFF222222), Color(0xFF555655), Color(0xFFEBEBEB), c.accent, placeholder = Color(0xFFD9D9D9))
    } else {
        val d = PaletteDark
        PaletteColors(c.row, c.layerRow, c.thumb.copy(alpha = 0.25f), c.coloursSheet, d.Name, d.Dots, d.Modes, d.Check, cardsCard = d.CardsCard, modesInk = d.ModesInk, placeholder = d.Placeholder)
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
            tr("Palettes"), Modifier.offset(PocketSize.SheetTitleX - PocketSize.SheetInset, top + s.TitleTop), color = c.title,
            fontSize = PocketSize.SheetTitleSize.value.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1,
        )
        val addAt = remember { AnchorBox() }
        // the buttons keep to the right edge on a wider phone
        val extra = LocalWidthExtra.current
        Box(Modifier.offset(stretched(s.CameraX, extra), top + s.ButtonsTop)) {
            RoundButton(PcIcons.MenuCamera, tr("Create palette from camera"), size = s.Button, fill = c.glass) { runCatching { camera.launch(null) } }
        }
        Box(Modifier.offset(stretched(s.AddX, extra), top + s.ButtonsTop).anchored(addAt, density)) {
            RoundButton(PcIcons.Add, tr("Add palette"), size = s.Button, fill = c.glass) {
                val at = addAt.at ?: return@RoundButton
                vm.menu = glassMenu(
                    listOf(
                        listOf(
                            MenuItem(tr("Create new palette"), PcIcons.ModePalettes) { store.createNew() },
                            MenuItem(tr("New from file"), PcIcons.MenuFolder) { runCatching { file.launch(arrayOf("*/*")) } },
                            MenuItem(tr("New from photos"), PcIcons.MenuPhoto) {
                                runCatching { photos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
                            },
                        ),
                        listOf(MenuItem(tr("Restore example palettes"), PcIcons.MenuRestore) { store.restoreExamples() }),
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
        for ((i, pair) in listOf(tr("Compact") to PcIcons.CardCompact, tr("Cards") to PcIcons.CardStack).withIndex()) {
            val on = (i == 1) == cards
            Row(
                Modifier.weight(1f).fillMaxSize().clip(CircleShape).background(if (on) c.accent else Color.Transparent).clickable { onChoose(i == 1) },
                horizontalArrangement = androidx.compose.foundation.layout.Arrangement.Center, verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(pair.second, null, Modifier.size(22.dp), tint = if (on) c.onAccent else k.modesInk)
                Spacer(Modifier.width(8.dp))
                Text(pair.first, color = if (on) c.onAccent else k.modesInk, fontSize = 15.sp, fontWeight = if (on) FontWeight.SemiBold else FontWeight.Normal)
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
    val shape = SmoothCornerShape(s.CardCorner)
    val extra = LocalWidthExtra.current
    val (gridWidth, gridHeight) = paletteGridSize(extra)
    val tall = if (cards) cardsCardHeight(cardsSlots(p.colors).size, extra) else s.CardHeight
    val dotsAt = remember { AnchorBox() }
    Box(Modifier.padding(start = s.CardX).size(stretched(s.CardWidth, extra), tall).clip(shape).background(if (cards) k.cardsCard else k.card).border(if (cards) s.CardsRim else s.Rim, if (cards && LocalPocketColors.current.light) Color(0xFFC5C5C5) else k.rim, shape)) {
        if (active) {
            Box(
                Modifier.offset(s.CheckCentreX - s.Check / 2, s.HeaderCentreY - s.Check / 2).size(s.Check).clip(CircleShape).background(k.check),
                contentAlignment = Alignment.Center,
            ) {
                Icon(PcIcons.Tick, null, Modifier.size(10.dp), tint = Color.White)
            }
        }
        // a tap on the name renames it: typed afresh over the old name, kept at Return
        val nameAt = Modifier.offset(if (active) s.NameX else s.NameXUnchecked, s.NameBaseline - 14.dp).width(stretched(260.dp, extra))
        if (store.renaming == i) {
            PaletteNameField(p.name, k, nameAt) { typed -> store.onPalette(i, p) { store.rename(it, typed) } }
        } else {
            Text(
                p.name, nameAt.clickable { store.renaming = i }, color = k.name,
                fontSize = s.NameSize.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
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
            CardsGrid(vm, i, p, k, Modifier.offset(s.CardsX, s.CardsTop), extra)
        } else {
            CompactGrid(vm, i, p, k, Modifier.offset(s.GridX, s.GridTop).size(gridWidth, gridHeight), extra)
        }
    }
}

/**
 * A palette's name typed again (as measured): empty, the old name [old] a dim placeholder and the
 * caret at its start, the keyboard up with capitals for a sentence; Return (or leaving it) keeps
 * what was typed ([onDone]: a blank name keeps the old one).
 */
@Composable
private fun PaletteNameField(old: String, k: PaletteColors, modifier: Modifier, onDone: (String) -> Unit) {
    val c = LocalPocketColors.current
    var text by remember { mutableStateOf("") }
    val focus = remember { androidx.compose.ui.focus.FocusRequester() }
    var focused by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { focus.requestFocus() }
    androidx.compose.foundation.text.BasicTextField(
        text, { text = it.take(64) },
        modifier.focusRequester(focus).onFocusChanged { f ->
            if (f.isFocused) focused = true else if (focused) onDone(text)
        },
        textStyle = androidx.compose.ui.text.TextStyle(color = k.name, fontSize = PaletteSize.NameSize.sp, fontWeight = FontWeight.Bold),
        singleLine = true,
        keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(
            capitalization = androidx.compose.ui.text.input.KeyboardCapitalization.Sentences,
            imeAction = androidx.compose.ui.text.input.ImeAction.Default,
        ),
        keyboardActions = androidx.compose.foundation.text.KeyboardActions { onDone(text) },
        cursorBrush = androidx.compose.ui.graphics.SolidColor(c.accent),
        decorationBox = { inner ->
            Box {
                if (text.isEmpty()) Text(old, color = k.placeholder, fontSize = PaletteSize.NameSize.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                inner()
            }
        },
    )
}

/** The "…" menu: Set as active (unless it is), Duplicate, Share | Delete, which asks first. */
private fun paletteMenu(vm: PocketViewModel, context: Context, i: Int, active: Boolean): List<List<MenuItem>> {
    val store = vm.palettes
    val was = store.palettes.getOrNull(i)
    val first = buildList {
        if (!active) add(MenuItem(tr("Set as active"), PcIcons.MenuCheckCircle) { store.onPalette(i, was) { store.makeActive(it) } })
        add(MenuItem(tr("Duplicate"), PcIcons.MenuDuplicate) { store.onPalette(i, was) { store.duplicate(it) } })
        add(MenuItem(tr("Share"), PcIcons.MenuShare) { store.onPalette(i, was) { store.share(context, it) } })
    }
    val delete = MenuItem(tr("Delete"), PcIcons.MenuTrash, danger = true) {
        vm.alert = deleteAlert(tr("Delete Palette"), tr("Do you want to delete this palette? You can't undo this.")) { store.onPalette(i, was) { store.delete(it) } }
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
    val pick = LocalSwatchPick.current ?: vm::useColour
    Canvas(
        modifier.clip(SmoothCornerShape(s.GridCorner)).anchored(gridAt, density).pointerInput(i, p) {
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
                    if (rgb != null) pick(rgb) else vm.session?.let { ss -> vm.palettes.setSwatch(i, slot, rgbOf(ss.color())) }
                },
                onLongPress = { o ->
                    val slot = slotAt(o) ?: return@detectTapGestures
                    if (p.colors[slot] == null) return@detectTapGestures
                    val grid = gridAt.at ?: return@detectTapGestures
                    val (x, y) = paletteCell(slot, extra)
                    val cell = Anchor(grid.left + x - s.GridX, grid.top + y - s.GridTop, grid.left + x - s.GridX + paletteCellWidth(extra), grid.top + y - s.GridTop + s.Cell)
                    val (mx, my) = swatchMenuOrigin(cell, screenWidth)
                    vm.menu = MenuShown(listOf(listOf(MenuItem(tr("Clear swatch"), PcIcons.MenuTrash, danger = true) { vm.palettes.onPalette(i, p) { vm.palettes.setSwatch(it, slot, null) } })), mx, my)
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

/**
 * Cards: the palette's colours as touching squares, three across, each named at its foot. A tap
 * paints with one, a hold offers to clear it; an empty palette shows one grey square that keeps
 * the colour in use.
 */
@Composable
private fun CardsGrid(vm: PocketViewModel, i: Int, p: Palette, k: PaletteColors, modifier: Modifier, extra: Dp) {
    val s = PaletteSize
    val pick = LocalSwatchPick.current ?: vm::useColour
    val density = LocalDensity.current
    val screenWidth = LocalConfiguration.current.screenWidthDp.dp
    val slots = cardsSlots(p.colors)
    val cell = cardsCell(extra)
    Box(modifier.size(cell * s.CARD_COLUMNS, cell * cardsRows(slots.size))) {
        if (slots.isEmpty()) {
            Box(Modifier.size(cell).background(k.empty).clickable { vm.session?.let { ss -> vm.palettes.setSwatch(i, 0, rgbOf(ss.color())) } })
        }
        slots.forEachIndexed { n, slot ->
            val rgb = p.colors[slot] ?: return@forEachIndexed
            val at = remember { AnchorBox() }
            Box(
                Modifier.offset(cell * (n % s.CARD_COLUMNS), cell * (n / s.CARD_COLUMNS)).size(cell).anchored(at, density).background(rgbColour(rgb)).pointerInput(i, p, slot) {
                    detectTapGestures(
                        onTap = { pick(rgb) },
                        onLongPress = {
                            val a = at.at ?: return@detectTapGestures
                            val (mx, my) = swatchMenuOrigin(a, screenWidth)
                            vm.menu = MenuShown(listOf(listOf(MenuItem(tr("Clear swatch"), PcIcons.MenuTrash, danger = true) { vm.palettes.onPalette(i, p) { vm.palettes.setSwatch(it, slot, null) } })), mx, my)
                        },
                    )
                },
            ) {
                Text(
                    colourName(rgb.toUInt()), Modifier.align(Alignment.BottomStart).padding(start = s.CardsNameX, end = s.CardsNameX, bottom = s.CardsNameBaseline - 3.5.dp),
                    color = if (lightSwatch(rgb)) Color.Black else Color.White, fontSize = 14.sp, lineHeight = 16.sp, maxLines = 2, overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/** Whether a swatch is light enough for black words over it (else white). */
fun lightSwatch(rgb: Int): Boolean {
    val r = (rgb shr 16) and 0xFF
    val g = (rgb shr 8) and 0xFF
    val b = rgb and 0xFF
    return 0.299 * r + 0.587 * g + 0.114 * b >= 140.0
}

/** What a palette's "…" menu opens from: its touch's width, 5.5 over and 4.3 under its dots' middle. */
fun dotsAnchor(touch: Anchor): Anchor = Anchor(touch.left, touch.centreY - 5.5.dp, touch.right, touch.centreY + 4.3.dp)
