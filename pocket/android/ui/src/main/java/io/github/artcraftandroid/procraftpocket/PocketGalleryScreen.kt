package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.tr
import android.graphics.BitmapFactory
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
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
import androidx.compose.foundation.layout.BoxScope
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
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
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
    // as the artworks change, picks that went drop out, and Select ends with the last artwork gone
    var had by remember { mutableIntStateOf(vm.items.size) }
    LaunchedEffect(vm.items) {
        val (still, left) = selectionAfterChange(selecting, picked, had, vm.items.map { it.dir }, inStack = vm.openStack != null)
        selecting = still
        picked = left
        had = vm.items.size
    }
    val context = LocalContext.current
    val density = androidx.compose.ui.platform.LocalDensity.current
    var previewing by remember { mutableStateOf<List<GalleryItem>?>(null) }
    // a long press lifts an artwork to drag onto another (a stack); a swipe opens a cell's menu
    var drag by remember { mutableStateOf<GalleryDrag?>(null) }
    var swiped by remember { mutableStateOf<String?>(null) }
    val thumbs = remember { mutableMapOf<String, androidx.compose.ui.geometry.Rect>() }
    val cells = remember { mutableMapOf<String, androidx.compose.ui.geometry.Rect>() }
    // the artwork or stack held over long enough to tint: a drop there stacks; sooner, it reorders
    var tinted by remember { mutableStateOf<String?>(null) }
    val overNow = drag?.takeIf { it.moved && vm.openStack == null }?.over(thumbs)
    LaunchedEffect(overNow) {
        tinted = null
        val target = overNow ?: return@LaunchedEffect
        kotlinx.coroutines.delay(GalleryPress.TINT_MS)
        tinted = target
        // held on a stack a little longer, it springs open, the artwork still in hand
        val stack = vm.items.firstOrNull { it.dir == target && it.isStack } ?: return@LaunchedEffect
        kotlinx.coroutines.delay(GalleryPress.SPRING_MS - GalleryPress.TINT_MS)
        if (drag != null) {
            tinted = null
            vm.showStack(stack)
        }
    }
    fun dropped(d: GalleryDrag) {
        val open = vm.openStack
        val slack = with(density) { (PocketSize.GalleryGap / 2).toPx() }
        val drop = galleryDrop(d.dir, d.at, vm.items.map { it.dir }, cells, thumbs, tinted, inStack = open != null, slack = slack)
        tinted = null
        when (drop) {
            is GalleryDrop.Onto -> vm.dropOnto(d.dir, drop.target)
            is GalleryDrop.Move -> vm.moveArtwork(d.dir, drop.to, open?.dir)
            GalleryDrop.Stay -> Unit
        }
    }
    var boxAt by remember { mutableStateOf(androidx.compose.ui.geometry.Offset.Zero) }
    val shareAt = remember { AnchorBox() }
    val toolAt = remember { List(5) { AnchorBox() } }
    fun tell(what: String) = android.widget.Toast.makeText(context, what, android.widget.Toast.LENGTH_SHORT).show()
    val photo = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { u -> u?.let { vm.importPhoto(it) } }
    val files = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { us ->
        if (us.isNotEmpty()) vm.importFiles(us) { n -> tell(if (n == 1) tr("A file couldn't be imported.") else tr("{0} files couldn't be imported.", n)) }
    }
    // Back closes what is open over the gallery, the innermost first; only with nothing open does the app go
    val backCloses = galleryBack(
        GalleryOpen(
            alert = vm.alert != null, menu = vm.menu != null, preview = previewing != null, customCanvas = vm.customCanvasOpen,
            newCanvas = vm.newCanvasOpen, deleting = vm.deleting != null, cellMenu = swiped != null, selecting = selecting, stack = vm.openStack != null,
        ),
    )
    androidx.activity.compose.BackHandler(enabled = backCloses != null) {
        when (backCloses) {
            GalleryBack.Alert -> vm.alert = null
            GalleryBack.Menu -> vm.menu = null
            GalleryBack.Preview -> previewing = null
            GalleryBack.CustomCanvas -> vm.closeCustomCanvas()
            GalleryBack.NewCanvas -> vm.newCanvasOpen = false
            GalleryBack.CellMenu -> swiped = null
            GalleryBack.Select -> {
                selecting = false
                picked = emptySet()
            }
            GalleryBack.Stack -> vm.closeStack()
            // the Deleting card: the artworks go on going, and the app stays until they have
            GalleryBack.Wait, null -> Unit
        }
    }
    BoxWithConstraints(
        Modifier.fillMaxSize().background(c.gallery).onGloballyPositioned { boxAt = it.positionInRoot() }
            // a tap on the gallery's free space closes a cell's menu
            .pointerInput(swiped) { if (swiped != null) detectTapGestures { swiped = null } }
            // a lifted artwork is followed and dropped here, not in its cell, which may go meanwhile (a
            // stack springing open in the gallery's place, or the cell scrolled away)
            .pointerInput(Unit) {
                awaitPointerEventScope {
                    while (true) {
                        val e = awaitPointerEvent(androidx.compose.ui.input.pointer.PointerEventPass.Initial)
                        val d = drag ?: continue
                        val ch = e.changes.firstOrNull() ?: continue
                        // (the grid doesn't scroll under it)
                        e.changes.forEach { it.consume() }
                        val at = boxAt + ch.position
                        if (!ch.pressed) {
                            drag = null
                            if (d.moved) dropped(d.copy(at = at)) else tinted = null
                        } else if (d.moved || (at - d.at).getDistance() > viewConfiguration.touchSlop) {
                            drag = d.copy(at = at, moved = true)
                        }
                    }
                }
            },
    ) {
        val insets = WindowInsets.safeDrawing.asPaddingValues()
        val top = insets.calculateTopPadding()
        val landscape = maxWidth > maxHeight
        val screenHeight = maxHeight
        val side = insets.calculateLeftPadding(androidx.compose.ui.unit.LayoutDirection.Ltr)
        val grid = galleryGrid(maxWidth, landscape, side)
        Column(Modifier.fillMaxSize()) {
            val titleX = if (landscape) side else PocketSize.GalleryTitleX
            val titleTop = if (landscape) 26.dp else top + PocketSize.GalleryTitleTop
            val stack = vm.openStack
            if (stack == null) Wordmark(Modifier.padding(start = titleX, top = titleTop)) else StackTitle(stack.name, titleX, titleTop) { vm.closeStack() }
            LazyVerticalGrid(
                GridCells.Fixed(grid.columns),
                Modifier.fillMaxSize(),
                // (the wordmark stands 3 lower upright: the grid keeps its place)
                // (an open stack's 1 lower)
                contentPadding = PaddingValues(
                    start = grid.left, end = grid.left, bottom = 96.dp,
                    top = (if (landscape) 4.dp else 4.dp - (PocketSize.GalleryTitleTop - 26.dp)) + (if (stack != null) StackScreen.GridLower else 0.dp),
                ),
                horizontalArrangement = Arrangement.spacedBy(PocketSize.GalleryGap),
                verticalArrangement = Arrangement.spacedBy(PocketSize.GalleryGap),
            ) {
                items(vm.items, key = { it.dir }) { item ->
                    // a cell scrolled away no longer takes a drop
                    DisposableEffect(item.dir) {
                        onDispose {
                            thumbs.remove(item.dir)
                            cells.remove(item.dir)
                        }
                    }
                    GalleryCell(
                        item, grid, selecting, item.dir in picked,
                        CellLook(ghost = drag?.let { it.moved && it.dir == item.dir } == true, hovered = tinted == item.dir, menu = swiped == item.dir),
                        onThumb = { thumbs[item.dir] = it },
                        onCell = { cells[item.dir] = it },
                        onTap = {
                            when {
                                swiped != null -> swiped = null
                                selecting -> picked = if (item.dir in picked) picked - item.dir else picked + item.dir
                                item.isStack -> vm.showStack(item)
                                !vm.busy -> vm.open(item)
                            }
                        },
                        onLift = { at, grab, size -> if (!selecting && !item.isStack) drag = GalleryDrag(item, at, grab, size, moved = false) },
                        onSwipe = { open -> swiped = if (open) item.dir else null },
                        swipeActions = listOf(
                            {
                                val dirs = artworksOf(vm.items, listOf(item.dir)).map { it.dir }
                                shareAt.at?.let { at -> vm.menu = glassMenu(listOf(GALLERY_SHARE_FORMATS.map { f -> MenuItem(f) { vm.shareArtworks(context, dirs, f) { tell(tr("The artwork couldn't be shared.")) } } }), at, screenHeight) }
                                swiped = null
                            },
                            { vm.duplicateArtworks(listOf(item.dir)); swiped = null },
                            {
                                swiped = null
                                vm.alert = cellDeleteAlert(item.isStack) { vm.deleteArtworks(listOf(item.dir)) }
                            },
                        ),
                        shareAt = shareAt,
                    )
                }
            }
        }
        // on the safe area's foot; on a bar of back/home buttons, standing 8 above it as the sheets do
        val bottom = galleryToolbarBottom(insets.calculateBottomPadding(), footButtons())
        Row(
            Modifier.align(Alignment.BottomEnd).padding(end = PocketSize.GalleryNewRight, bottom = bottom),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(PocketSize.GalleryToolbarToNew),
        ) {
            // within a stack there's no Stack (stacks never nest); with nothing picked the tools are greyed
            val inStack = vm.openStack != null
            val shareSlot = if (inStack) 1 else 2
            val tools: List<Pair<ImageVector, () -> Unit>> = if (!selecting) {
                listOf(
                    PcIcons.MenuCheckCircle to { selecting = true },
                    PcIcons.Folder to { runCatching { files.launch(arrayOf("*/*")) }; Unit },
                    PcIcons.MenuPhoto to { runCatching { photo.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }; Unit },
                )
            } else {
                listOfNotNull(
                    if (inStack) null else PcIcons.CardStack to { vm.stackArtworks(picked); picked = emptySet() },
                    PcIcons.Preview to { artworksOf(vm.items, picked).takeIf { it.isNotEmpty() }?.let { previewing = it }; Unit },
                    PcIcons.ShareOut to {
                        val chosen = artworksOf(vm.items, picked).map { it.dir }
                        toolAt[shareSlot].at?.takeIf { chosen.isNotEmpty() }?.let { at ->
                            vm.menu = glassMenu(
                                listOf(GALLERY_SHARE_FORMATS.map { f -> MenuItem(f) { vm.shareArtworks(context, chosen, f) { tell(tr("The artworks couldn't be shared.")) } } }),
                                at, screenHeight,
                            )
                        }
                        Unit
                    },
                    PcIcons.Duplicate to { vm.duplicateArtworks(picked); picked = emptySet() },
                    PcIcons.Trash to {
                        val chosen = picked
                        if (chosen.isNotEmpty()) {
                            vm.alert = deleteAlert(if (chosen.size == 1) tr("Delete this artwork?") else tr("Delete these artworks?"), tr("You can't undo this.")) {
                                vm.deleteArtworks(chosen)
                                picked = emptySet()
                            }
                        }
                    },
                )
            }
            Row(
                Modifier.height(PocketSize.GalleryToolbarHeight).shadow(6.dp, CircleShape).clip(CircleShape).background(c.glass).padding(horizontal = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                for ((i, tool) in tools.withIndex()) {
                    val (icon, act) = tool
                    Box(Modifier.size(PocketSize.GalleryToolbarPitch, 45.dp).anchored(toolAt[i], density).clickable(onClick = act), contentAlignment = Alignment.Center) {
                        Icon(icon, null, Modifier.size(30.dp), tint = galleryToolTint(c, greyed = selecting && picked.isEmpty()))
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
        // the artwork lifted, following the finger
        drag?.takeIf { it.moved }?.let { d -> DraggedThumb(d, boxAt, grid.thumbBox) }
        vm.deleting?.let { DeletingCard(it) }
        if (vm.newCanvasOpen) NewCanvasSheet(vm, metrics.widthPixels, metrics.heightPixels)
        if (vm.customCanvasOpen) CustomCanvasPage(vm)
        previewing?.let { GalleryPreview(it) { previewing = null } }
        // a menu and the alert asking before something goes, over everything
        vm.menu?.let { MenuLayer(it) { vm.menu = null } }
        vm.alert?.let { AlertLayer(it) { vm.alert = null } }
    }
}

/** What is open over the gallery, for what Back closes ([galleryBack]). */
data class GalleryOpen(
    val alert: Boolean = false,
    val menu: Boolean = false,
    val preview: Boolean = false,
    val customCanvas: Boolean = false,
    val newCanvas: Boolean = false,
    val deleting: Boolean = false,
    val cellMenu: Boolean = false,
    val selecting: Boolean = false,
    val stack: Boolean = false,
)

/** What Back closes on the gallery ([Wait]: nothing, while the Deleting card shows). */
enum class GalleryBack { Alert, Menu, Preview, CustomCanvas, NewCanvas, Wait, CellMenu, Select, Stack }

/**
 * What Back closes on the gallery, the innermost first: an alert, a menu, Preview, the custom
 * canvas editor, the new-canvas sheet; while artworks are being deleted it waits; then a swiped
 * cell's menu, Select, and an open stack. Null with nothing open: the app goes, as Back leaves any.
 */
fun galleryBack(open: GalleryOpen): GalleryBack? = when {
    open.alert -> GalleryBack.Alert
    open.menu -> GalleryBack.Menu
    open.preview -> GalleryBack.Preview
    open.customCanvas -> GalleryBack.CustomCanvas
    open.newCanvas -> GalleryBack.NewCanvas
    open.deleting -> GalleryBack.Wait
    open.cellMenu -> GalleryBack.CellMenu
    open.selecting -> GalleryBack.Select
    open.stack -> GalleryBack.Stack
    else -> null
}

/**
 * Select mode once the gallery's artworks go from [had] to those in [dirs]: the picks that went drop
 * out, and the mode ends when the last artwork goes (Select on an empty gallery stays until Done);
 * within a stack ([inStack]) it stays on, the stack emptied, its tools greyed.
 */
fun selectionAfterChange(selecting: Boolean, picked: Set<String>, had: Int, dirs: List<String>, inStack: Boolean = false): Pair<Boolean, Set<String>> =
    (selecting && (inStack || !(had > 0 && dirs.isEmpty()))) to picked.filterTo(LinkedHashSet()) { it in dirs }

/** The gallery toolbar's glyphs: black in the light gallery, #A9A9A9 when [greyed] (Select with nothing picked). */
fun galleryToolTint(c: PocketColors, greyed: Boolean): androidx.compose.ui.graphics.Color = when {
    greyed -> if (c.light) GalleryPress.ToolGreyed else c.glyphDim
    c.light -> androidx.compose.ui.graphics.Color.Black
    else -> c.glyph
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
        modifier.height(42.dp), color = c.galleryTitle, fontSize = 34.sp, letterSpacing = PocketSize.TitleTracking,
    )
}

/**
 * An open stack's screen as measured (pocket-capture-9 k03, k07, d08), from the wordmark's box (its
 * left and top): the button back, the phone's 40 × 41 at (16, 74); in it a "<" (ink 12 × 19.3 from
 * (30, 85), its tip at (30.3, 94.7)), a 2.8-pt stroke with round ends, #3C3C3C (dark: the wordmark's
 * #EFEFEF); the stack's name bold from x 56 (its ink from 57), caps a little taller than the
 * wordmark's (an "S" 26.7 tall); the grid 1 lower than the gallery's.
 */
object StackScreen {
    val BackX = (-15.5).dp
    val BackY = (-2).dp
    val BackWidth = 40.dp
    val BackHeight = 41.dp
    /** The chevron's three points in the button: its upper arm's end, its tip, its lower arm's end (the stroke's middle). */
    val ArmX = 24.6.dp
    val ArmTop = 12.4.dp
    val TipX = 15.4.dp
    val TipY = 20.7.dp
    val ArmBottom = 28.9.dp
    val Stroke = 2.8.dp
    val ChevronLight = androidx.compose.ui.graphics.Color(0xFF3C3C3C)
    val NameX = 24.5.dp
    val NameSize = 35.sp
    val GridLower = 1.dp
}

/** An open stack's name in the wordmark's place ([x], [top]: the wordmark's box); the chevron before it and the name itself both go back to the gallery (as measured). */
@Composable
private fun StackTitle(name: String, x: androidx.compose.ui.unit.Dp, top: androidx.compose.ui.unit.Dp, back: () -> Unit) {
    val c = LocalPocketColors.current
    val s = StackScreen
    val ink = if (c.light) s.ChevronLight else c.galleryTitle
    Box(Modifier.fillMaxWidth().padding(top = top + s.BackY).height(42.dp - s.BackY)) {
        Box(
            Modifier.offset(x = x + s.BackX).size(s.BackWidth, s.BackHeight).clickable(onClickLabel = tr("Back"), onClick = back),
        ) {
            androidx.compose.foundation.Canvas(Modifier.fillMaxSize()) {
                val p = androidx.compose.ui.graphics.Path().apply {
                    moveTo(s.ArmX.toPx(), s.ArmTop.toPx())
                    lineTo(s.TipX.toPx(), s.TipY.toPx())
                    lineTo(s.ArmX.toPx(), s.ArmBottom.toPx())
                }
                drawPath(
                    p, ink,
                    style = androidx.compose.ui.graphics.drawscope.Stroke(
                        s.Stroke.toPx(), cap = androidx.compose.ui.graphics.StrokeCap.Round, join = androidx.compose.ui.graphics.StrokeJoin.Round,
                    ),
                )
            }
        }
        Text(
            name, Modifier.padding(start = x + s.NameX, end = 16.dp).offset(y = -s.BackY).clickable(onClickLabel = tr("Back"), onClick = back), color = c.galleryTitle,
            fontSize = s.NameSize, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1, overflow = TextOverflow.Ellipsis,
        )
    }
}

/**
 * A stack's cell as the phone fans it (pocket-capture-9): its top artwork's card upright in front,
 * the 2nd one's behind it turned this far clockwise, the 3rd's as far counter-clockwise, all about
 * the same middle (the rims' fits 8.5 to 9.0, light and dark); only three cards, however many it holds.
 */
object StackFan {
    const val TURN_DEGREES = 8.7f
    const val CARDS = 3

    /** How far the stack's [index]th artwork's card is turned (degrees clockwise). */
    fun turn(index: Int): Float = when (index) {
        1 -> TURN_DEGREES
        2 -> -TURN_DEGREES
        else -> 0f
    }

    /**
     * How far down from its foot on the thumbnails' line a card [back] tall stands behind a top card
     * [front] tall (every card stands on that line): up to share the top card's middle, as the
     * phone's cards turn about one middle, but never lower than its own foot, so a tall card behind
     * a wide, low one doesn't hang into the names below.
     */
    fun drop(front: androidx.compose.ui.unit.Dp, back: androidx.compose.ui.unit.Dp): androidx.compose.ui.unit.Dp =
        minOf(0.dp, (back - front) / 2)
}

/** How wide (and tall) a square of [side] stands turned [degrees]: the measured back card's frame. */
fun turnedSpan(side: Float, degrees: Float): Float {
    val a = Math.toRadians(degrees.toDouble())
    return (side * (kotlin.math.abs(kotlin.math.cos(a)) + kotlin.math.abs(kotlin.math.sin(a)))).toFloat()
}

/** The gallery's long press, as measured: the cell pressed down to 0.87, the thumbnail lifted to 1.10 after this long. */
object GalleryPress {
    const val PRESSED = 0.87f
    const val LIFTED = 1.10f
    const val LIFT_MS = 400L
    /** The dragged artwork's cell: its thumbnail this faded. */
    const val GHOST = 0.38f
    /** What hovering over another artwork tints its thumbnail. */
    val Hover = androidx.compose.ui.graphics.Color(0xFFE5F1FF)
    /** Held over an artwork or stack this long, it tints, and a drop there stacks (a quick drop, ~0.5 s, reorders). */
    const val TINT_MS = 700L
    /** Held over a stack this long, the stack springs open (seen at 1 to 1.5 s). */
    const val SPRING_MS = 1200L
    /** The dragged copy: this opaque (a blue line under it read #E9F3FD through its white). */
    const val DRAGGED_ALPHA = 0.85f
    /** A gallery tool greyed (Select with nothing picked). */
    val ToolGreyed = androidx.compose.ui.graphics.Color(0xFFA9A9A9)
    /** A swipe this far sideways opens the cell's menu. */
    val SwipeOpens = 24.dp
    /** The menu: three buttons 141 × 38, 42 apart, from 27.7 under the cell's top, centred across it. */
    val MenuWidth = 141.dp
    val MenuButton = 38.dp
    val MenuPitch = 42.dp
    val MenuTop = 27.7.dp
    val MenuCorner = 12.dp
    /** The menu's Share and Duplicate on the dark interface: dark glass (Duplicate a little bluer), labels #A8A8A8 (d09). */
    val MenuDark = listOf(androidx.compose.ui.graphics.Color(0xFF2C2C2C), androidx.compose.ui.graphics.Color(0xFF292B2F))
    val MenuDarkLabel = androidx.compose.ui.graphics.Color(0xFFA8A8A8)
}

/** An artwork lifted to drag: [at] the finger and [grab] its place on the thumbnail (root pixels), whether it has moved. */
data class GalleryDrag(
    val item: GalleryItem,
    val at: androidx.compose.ui.geometry.Offset,
    val grab: androidx.compose.ui.geometry.Offset,
    val thumbSize: androidx.compose.ui.geometry.Size,
    val moved: Boolean,
) {
    val dir: String get() = item.dir

    /** The other artwork whose thumbnail ([thumbs], root pixels) the finger is over. */
    fun over(thumbs: Map<String, androidx.compose.ui.geometry.Rect>): String? = galleryDropTarget(dir, at, thumbs)
}

/** The artwork other than [dragged] whose thumbnail in [thumbs] holds [at]. */
fun galleryDropTarget(dragged: String, at: androidx.compose.ui.geometry.Offset, thumbs: Map<String, androidx.compose.ui.geometry.Rect>): String? =
    thumbs.entries.firstOrNull { (dir, r) -> dir != dragged && r.contains(at) }?.key

/** What letting go of a dragged artwork does. */
sealed interface GalleryDrop {
    /** Onto an artwork or stack held over till it tinted: the two stacked there, or the artwork taken into the stack, on top. */
    data class Onto(val target: String) : GalleryDrop

    /** Moved to [to] in what is shown without it (into the open stack, from outside it, too). */
    data class Move(val to: Int) : GalleryDrop

    data object Stay : GalleryDrop
}

/**
 * Where an artwork [dragged] let go of at [at] goes, among the cells [shown] in order ([cells] and
 * their [thumbs], root pixels): onto the thumbnail under the finger if that one is [tinted] (not
 * within a stack: stacks never nest); otherwise before it (a quick drop reorders); in a cell's
 * margin or the gap beside it ([slack] wide each side), before or after that cell by its half;
 * over its own cell, or nowhere, it stays (taken into a stack that sprang open, it goes last).
 */
fun galleryDrop(
    dragged: String, at: androidx.compose.ui.geometry.Offset, shown: List<String>,
    cells: Map<String, androidx.compose.ui.geometry.Rect>, thumbs: Map<String, androidx.compose.ui.geometry.Rect>,
    tinted: String?, inStack: Boolean, slack: Float,
): GalleryDrop {
    val target = galleryDropTarget(dragged, at, thumbs)?.takeIf { it in shown }
    if (target != null && target == tinted && !inStack) return GalleryDrop.Onto(target)
    val others = shown - dragged
    val outside = dragged !in shown
    if (target != null) return GalleryDrop.Move(others.indexOf(target))
    val cell = shown.firstOrNull { dir -> cells[dir]?.let { r -> r.inflate(slack).contains(at) } == true }
    return when {
        cell == null -> if (outside) GalleryDrop.Move(others.size) else GalleryDrop.Stay
        cell == dragged -> GalleryDrop.Stay
        else -> {
            val i = others.indexOf(cell)
            GalleryDrop.Move(if (at.x < cells.getValue(cell).center.x) i else i + 1)
        }
    }
}

/** What a finger pressed on a gallery cell turned out to be before the long press would lift it. */
enum class CellPress { Tap, Taken, Swipe, Scroll }

/**
 * One change of the finger pressed on a cell, [moved] from where it went down: let go, a tap, unless
 * a button within the cell (its swipe menu's) took it ([consumed]: that button acts, the cell
 * doesn't open too); taken by the grid's scroll; past [slop], a swipe when more across than up or
 * down, else a scroll; null while it is still in doubt.
 */
fun cellPress(pressed: Boolean, consumed: Boolean, moved: androidx.compose.ui.geometry.Offset, slop: Float): CellPress? = when {
    !pressed -> if (consumed) CellPress.Taken else CellPress.Tap
    consumed -> CellPress.Scroll
    moved.getDistance() > slop -> if (kotlin.math.abs(moved.x) > kotlin.math.abs(moved.y)) CellPress.Swipe else CellPress.Scroll
    else -> null
}

/** How a cell shows: the one dragged faded, one hovered over tinted, one swiped showing its menu. */
data class CellLook(val ghost: Boolean = false, val hovered: Boolean = false, val menu: Boolean = false)

@Composable
private fun GalleryCell(
    item: GalleryItem, grid: GalleryGrid, selecting: Boolean, picked: Boolean, look: CellLook,
    onThumb: (androidx.compose.ui.geometry.Rect) -> Unit,
    onCell: (androidx.compose.ui.geometry.Rect) -> Unit,
    onTap: () -> Unit,
    onLift: (androidx.compose.ui.geometry.Offset, androidx.compose.ui.geometry.Offset, androidx.compose.ui.geometry.Size) -> Unit,
    onSwipe: (Boolean) -> Unit,
    swipeActions: List<() -> Unit>,
    shareAt: AnchorBox,
) {
    val c = LocalPocketColors.current
    val density = androidx.compose.ui.platform.LocalDensity.current
    var pressed by remember { mutableStateOf(false) }
    var lifted by remember { mutableStateOf(false) }
    var cellAt by remember { mutableStateOf(androidx.compose.ui.geometry.Offset.Zero) }
    var thumbAt by remember { mutableStateOf(androidx.compose.ui.geometry.Offset.Zero) }
    var thumbSize by remember { mutableStateOf(androidx.compose.ui.geometry.Size.Zero) }
    val scale by androidx.compose.animation.core.animateFloatAsState(if (pressed && !lifted) GalleryPress.PRESSED else 1f, label = "press")
    val lift by androidx.compose.animation.core.animateFloatAsState(if (lifted && !look.ghost) GalleryPress.LIFTED else 1f, label = "lift")
    val labels = if (look.ghost || look.menu) c.gallerySize.copy(alpha = 0.6f) else c.galleryName
    Box(
        Modifier.size(grid.cell).onGloballyPositioned {
            cellAt = it.positionInRoot()
            onCell(it.boundsInRoot())
        }
            .graphicsLayer { scaleX = scale; scaleY = scale }
            .pointerInput(item.dir, selecting, look.menu) {
                awaitEachGesture {
                    val down = awaitFirstDown(requireUnconsumed = false)
                    pressed = true
                    val slop = viewConfiguration.touchSlop
                    // a tap, a sideways swipe, a scroll of the grid (it takes the moves), or held: lifted
                    var moved = androidx.compose.ui.geometry.Offset.Zero
                    val ended = withTimeoutOrNull(GalleryPress.LIFT_MS) {
                        while (true) {
                            val e = awaitPointerEvent()
                            val ch = e.changes.firstOrNull { it.id == down.id } ?: return@withTimeoutOrNull CellPress.Taken
                            if (ch.pressed) moved = ch.position - down.position
                            val what = cellPress(ch.pressed, ch.isConsumed, moved, slop) ?: continue
                            if (what == CellPress.Swipe) ch.consume()
                            return@withTimeoutOrNull what
                        }
                        @Suppress("UNREACHABLE_CODE")
                        null as CellPress?
                    }
                    when (ended) {
                        CellPress.Tap -> { pressed = false; onTap() }
                        CellPress.Swipe -> {
                            // the swipe goes on: left far enough opens the menu, right closes it
                            var dx = moved.x
                            while (true) {
                                val e = awaitPointerEvent()
                                val ch = e.changes.firstOrNull { it.id == down.id } ?: break
                                dx = (ch.position - down.position).x
                                ch.consume()
                                if (!ch.pressed) break
                            }
                            pressed = false
                            val opens = GalleryPress.SwipeOpens.toPx()
                            if (dx < -opens) onSwipe(true) else if (dx > opens) onSwipe(false)
                        }
                        null -> if (selecting || look.menu) {
                            pressed = false
                        } else {
                            // held: the thumbnail lifts; the gallery follows the finger from here and drops
                            // it (letting go in place: nothing)
                            lifted = true
                            onLift(cellAt + down.position, down.position + cellAt - thumbAt, thumbSize)
                            while (true) {
                                val e = awaitPointerEvent()
                                val ch = e.changes.firstOrNull { it.id == down.id } ?: break
                                if (!ch.pressed) break
                            }
                            lifted = false
                            pressed = false
                        }
                        else -> pressed = false
                    }
                }
            },
    ) {
        // a stack shows its top artwork, the next two fanned out behind it ([StackFan])
        val front = item.artworks.firstOrNull() ?: item
        val (w, h) = thumbnailFit(front.width, front.height, grid.thumbBox, grid.cell)
        Box(Modifier.fillMaxWidth().height(grid.nameTop - 12.dp), contentAlignment = Alignment.BottomCenter) {
            if (!look.menu && item.isStack && item.artworks.isEmpty()) {
                // an emptied stack draws no card; where one would be still takes a dragged artwork
                Box(Modifier.padding(bottom = 10.dp).size(grid.thumbBox).onGloballyPositioned { onThumb(it.boundsInRoot()) })
            } else if (!look.menu) {
                for (i in StackFan.CARDS - 1 downTo 1) {
                    val back = item.artworks.getOrNull(i) ?: continue
                    val (bw, bh) = thumbnailFit(back.width, back.height, grid.thumbBox, grid.cell)
                    Box(
                        Modifier.offset(y = StackFan.drop(h, bh)).padding(bottom = 10.dp).size(bw, bh)
                            .graphicsLayer { rotationZ = StackFan.turn(i); scaleX = lift; scaleY = lift; alpha = if (look.ghost) GalleryPress.GHOST else 1f }
                            .thumbCard(grid.thumbBox, c.light),
                    ) { Thumbnail(back) }
                }
                Box(
                    Modifier.padding(bottom = 10.dp).size(w, h)
                        .onGloballyPositioned {
                            thumbAt = it.positionInRoot()
                            thumbSize = it.size.let { z -> androidx.compose.ui.geometry.Size(z.width.toFloat(), z.height.toFloat()) }
                            onThumb(it.boundsInRoot())
                        }
                        .graphicsLayer { scaleX = lift; scaleY = lift; alpha = if (look.ghost) GalleryPress.GHOST else 1f }
                        .thumbCard(grid.thumbBox, c.light, lifted = lifted && !look.ghost),
                ) {
                    Thumbnail(front)
                    // (its white reads #E5F1FF: the tint multiplies)
                    if (look.hovered) {
                        androidx.compose.foundation.Canvas(Modifier.fillMaxSize()) {
                            drawRect(GalleryPress.Hover, blendMode = androidx.compose.ui.graphics.BlendMode.Multiply)
                        }
                    }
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
        }
        if (look.menu) SwipeMenu(swipeActions, shareAt)
        Column(Modifier.fillMaxWidth().offset(y = grid.nameTop - 3.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(item.name, color = labels, fontSize = 13.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(if (item.isStack) stackCount(item.artworks.size) else "${item.width} × ${item.height}px", color = if (look.ghost || look.menu) labels else c.gallerySize, fontSize = 10.5.sp, maxLines = 1)
        }
    }
}

/** A swiped cell's menu in its thumbnail's place: Share and Duplicate on light-blue glass (dark glass on the dark interface), Delete red. */
@Composable
private fun BoxScope.SwipeMenu(actions: List<() -> Unit>, shareAt: AnchorBox) {
    val c = LocalPocketColors.current
    val p = GalleryPress
    val density = androidx.compose.ui.platform.LocalDensity.current
    val fills = if (c.light) {
        listOf(androidx.compose.ui.graphics.Color(0xFFD8EBFE), androidx.compose.ui.graphics.Color(0xFFC1E3FD))
    } else {
        p.MenuDark
    }
    for ((i, label) in listOf(tr("Share"), tr("Duplicate"), tr("Delete")).withIndex()) {
        val red = i == 2
        Box(
            Modifier.align(Alignment.TopCenter).offset(y = p.MenuTop + p.MenuPitch * i).size(p.MenuWidth, p.MenuButton)
                .then(if (i == 0) Modifier.anchored(shareAt, density) else Modifier)
                .clip(SmoothCornerShape(p.MenuCorner))
                .background(if (red) androidx.compose.ui.graphics.Color(0xFFFD5F4D) else fills[i % 2])
                .clickable { actions.getOrNull(i)?.invoke() },
            contentAlignment = Alignment.Center,
        ) {
            Text(label, color = if (red) androidx.compose.ui.graphics.Color.White else if (c.light) androidx.compose.ui.graphics.Color(0xFF353535) else p.MenuDarkLabel, fontSize = 14.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
        }
    }
}

/** The lifted artwork following the finger, as big as lifted, with its soft shadow ([boxAt]: the gallery's place, root pixels; [box]: the grid's thumbnail box). */
@Composable
private fun DraggedThumb(d: GalleryDrag, boxAt: androidx.compose.ui.geometry.Offset, box: androidx.compose.ui.unit.Dp) {
    val density = androidx.compose.ui.platform.LocalDensity.current
    val (w, h) = with(density) { (d.thumbSize.width.toDp()) to (d.thumbSize.height.toDp()) }
    Box(
        Modifier.offset { androidx.compose.ui.unit.IntOffset((d.at.x - d.grab.x - boxAt.x).toInt(), (d.at.y - d.grab.y - boxAt.y).toInt()) }
            .size(w, h).graphicsLayer { scaleX = GalleryPress.LIFTED; scaleY = GalleryPress.LIFTED; alpha = GalleryPress.DRAGGED_ALPHA }
            .thumbCard(box, LocalPocketColors.current.light, lifted = true),
    ) { Thumbnail(d.item) }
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
        SheetHeader(tr("New canvas"), titleX = PocketSize.NewCanvasTitleX, titleSize = PocketSize.NewCanvasTitleSize) { RoundButton(PcIcons.Add, tr("Create New Canvas Preset")) { vm.openCustomCanvas() } }
        Column(Modifier.verticalScroll(rememberScrollState())) {
            RowGroup {
                GroupRow(tr("Screen Size"), onClick = { vm.newCanvas(screenWidth, screenHeight) }) {
                    ValuePill("sRGB")
                    Spacer(Modifier.size(6.dp))
                    ValuePill("$sw × ${sh}px")
                }
            }
            RowGroup {
                for (p in presets + vm.userPresets) PresetRow(p) { vm.newCanvas(p) }
            }
            // the kinds of artwork the plugins on make, each the screen's size
            val kinds = remember { artworkKinds(vm.plugins.plugins) }
            if (kinds.isNotEmpty()) {
                RowGroup {
                    for (kind in kinds) {
                        GroupRow(kind.label, onClick = { vm.newKindCanvas(kind.key, screenWidth, screenHeight) }) {
                            ValuePill("sRGB") // i18n: literal
                            Spacer(Modifier.size(6.dp))
                            ValuePill("$sw × ${sh}px")
                        }
                    }
                }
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

/**
 * The Deleting card as measured (pocket-capture-9 k12a): 361 × 214, corners 35, centred over the
 * shade; a blue bin 22.3 across and "Deleting" bold on a line centred 40.5 down; the artwork's name
 * under it (its caps from 80 down); a blue disc 76.7 across from 114.6 down.
 */
object DeletingSize {
    val Width = 361.dp
    val Height = 214.dp
    val Corner = 35.dp
    val TitleCentre = 40.5.dp
    val Bin = 22.3.dp
    val NameTop = 76.dp
    val DiscTop = 114.6.dp
    val Disc = 76.7.dp
    val Blue = androidx.compose.ui.graphics.Color(0xFF0E8EFE)
    val InkLight = androidx.compose.ui.graphics.Color(0xFF222222)
}

/** The Deleting card over a shade while the gallery's artworks go ([Deleting]). */
@Composable
private fun DeletingCard(d: Deleting) {
    val c = LocalPocketColors.current
    val m = menuColors()
    val s = DeletingSize
    val ink = if (c.light) s.InkLight else m.ink
    Box(Modifier.fillMaxSize().background(exportColors().dim).pointerInput(Unit) { detectTapGestures { } }, contentAlignment = Alignment.Center) {
        val shape = SmoothCornerShape(s.Corner)
        Box(Modifier.size(s.Width, s.Height).clip(shape).background(m.card).border(1.dp, m.rim, shape)) {
            Row(Modifier.fillMaxWidth().height(s.TitleCentre * 2), horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically) {
                Icon(PcIcons.Trash, null, Modifier.size(s.Bin), tint = s.Blue)
                Spacer(Modifier.size(8.dp))
                Text(tr("Deleting"), color = ink, fontSize = 22.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1)
            }
            Text(
                d.name, Modifier.fillMaxWidth().offset(y = s.NameTop).padding(horizontal = 16.dp), color = ink, fontSize = 18.sp,
                textAlign = androidx.compose.ui.text.style.TextAlign.Center, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
            androidx.compose.foundation.Canvas(Modifier.offset((s.Width - s.Disc) / 2, s.DiscTop).size(s.Disc)) { drawCircle(s.Blue) }
        }
    }
}

/**
 * A swiped cell's Delete asks first: a stack as the phone asks ("Delete this group?", that its
 * artworks go and it can't be undone), an artwork as before.
 */
fun cellDeleteAlert(stack: Boolean, onDelete: () -> Unit): AlertShown =
    if (stack) {
        deleteAlert(tr("Delete this group?"), tr("Are you sure you want to delete these artworks?\nThis cannot be undone."), onDelete)
    } else {
        deleteAlert(tr("Delete this artwork?"), tr("You can't undo this."), onDelete)
    }
