package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.canvas.pictureTurn
import io.github.artcraftandroid.procraft.canvas.upright
import io.github.artcraftandroid.procraft.localized
import io.github.artcraftandroid.procraft.message
import io.github.artcraftandroid.procraft.tr
import android.app.Application
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Log
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraintsScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.paddingFromBaseline
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.canvas.windowPicture
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.ReferenceShows
import io.github.artcraftandroid.procraft.core.ReferenceSizes
import io.github.artcraftandroid.procraft.core.ReferenceView
import io.github.artcraftandroid.procraft.core.ReferenceWindowState
import io.github.artcraftandroid.procraft.ui.PcIcons
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/**
 * The Reference window as measured on a 390 × 844-pt phone, a square canvas open: a card 312
 * wide at the lower left, its bars over its picture.
 */
object ReferenceSize {
    /** Until it is sized: 312 wide, as tall with its bars as the canvas's shape makes it; 18 in from the left and above the bottom. */
    val FirstWidth = 312.dp
    val Inset = 18.dp
    val Corner = 22.dp

    /** The top bar (taller in Image mode, Clear and Import under the title) and the bottom one. */
    val TopBar = 64.dp
    val TopBarImage = 74.dp
    val BottomBar = 45.dp

    /** The title, bold, 21.3 in; its baseline 31.7 down. Clear and Import's baselines 60.4 down, Import 77.3 in. */
    val TitleX = 21.3.dp
    val TitleBaseline = 31.7.dp
    val ButtonsBaseline = 60.4.dp
    val ImportX = 77.3.dp

    /** Close: a 44-pt disc, its middle 31.7 down, 10 in from the right. */
    val Close = 44.dp
    val CloseMid = 31.7.dp
    val CloseEnd = 10.dp
    val CloseGlyph = 30.dp

    /** + (another window, while a plugin lets several be open): a disc as Close's, 8 to its left (not measured: the phone has one window). */
    val PlusGap = 8.dp

    /** The modes' capsule: 34 tall, 5.7 into the bottom bar, centred; segments 68 × 30, 12 apart, 2 inside it. */
    val TrackTop = 5.7.dp
    val TrackHeight = 34.dp
    val TrackPad = 2.dp
    val Segment = 68.dp
    val SegmentGap = 12.dp

    /** Import image: a 180 × 60 capsule in the middle of the window, a 24.6-pt picture glyph before its label. */
    val ImportWidth = 180.dp
    val ImportHeight = 60.dp
    val ImportGlyph = 24.6.dp

    /** The unseen size handles: 60 square, centred 12 in from the bottom corners and 15 up. */
    val Handle = 60.dp
    val HandleIn = 12.dp
    val HandleUp = 15.dp
}

/** The window's bars together in Canvas mode: what its size leaves out of its picture's height. */
val REFERENCE_BARS: Dp = ReferenceSize.TopBar + ReferenceSize.BottomBar

/**
 * The window's first size on a [canvasWidth] × [canvasHeight] canvas, points: 312 wide, its picture
 * as tall as makes the whole window (bars and all) the canvas's shape. The core then keeps it within
 * the window's least and most, and the screen.
 */
fun referenceFirstSize(canvasWidth: Int, canvasHeight: Int): Size {
    val w = ReferenceSize.FirstWidth.value
    val shape = if (canvasWidth > 0 && canvasHeight > 0) canvasHeight / canvasWidth.toFloat() else 1f
    return Size(w, (w * shape - REFERENCE_BARS.value).coerceAtLeast(0f))
}

/** Where a window [tall] points tall (bars and all) first goes on a screen [screenHeight] tall: 18 in from the left and above the bottom. */
fun referenceFirstPlace(screenHeight: Float, tall: Float): Offset =
    Offset(ReferenceSize.Inset.value, (screenHeight - ReferenceSize.Inset.value - tall).coerceAtLeast(0f))

/** The top bar's height in [mode]. */
fun referenceTopBar(mode: ReferenceMode): Dp = if (mode == ReferenceMode.Image) ReferenceSize.TopBarImage else ReferenceSize.TopBar

/** The modes' capsule's width with [segments] in it. */
fun referenceTrackWidth(segments: Int): Dp =
    ReferenceSize.TrackPad * 2 + ReferenceSize.Segment * segments + ReferenceSize.SegmentGap * (segments - 1).coerceAtLeast(0)

/** Segment [i]'s left edge inside the capsule. */
fun referenceSegmentX(i: Int): Dp = ReferenceSize.TrackPad + (ReferenceSize.Segment + ReferenceSize.SegmentGap) * i

/** The size handles' top left corners on a window [width] × [tall] at ([x], [y]): the left one's, then the right one's. */
fun referenceHandles(x: Dp, y: Dp, width: Dp, tall: Dp): List<Pair<Dp, Dp>> {
    val s = ReferenceSize
    val top = y + tall - s.HandleUp - s.Handle / 2
    return listOf(x + s.HandleIn - s.Handle / 2 to top, x + width - s.HandleIn - s.Handle / 2 to top)
}

/** How far down and right of the window whose + opened it another window opens, points (the Full interface's step). */
const val REFERENCE_STEP = 24f

/**
 * The state another Reference window opens with, opened by the + of the window [from] is: shown, showing the canvas,
 * whole, at [from]'s size and [REFERENCE_STEP] down and right of it (placed as the first is, where it hasn't been yet).
 */
fun referenceAdded(from: ReferenceWindowState): ReferenceWindowState = from.copy(
    shown = true,
    shows = ReferenceShows.CANVAS,
    x = if (from.placed) from.x + REFERENCE_STEP else 0f,
    y = if (from.placed) from.y + REFERENCE_STEP else 0f,
    canvasView = ReferenceView(1f, 0f, 0f),
    imageView = ReferenceView(1f, 0f, 0f),
)

/** What the window shows: the canvas as it is, or a picture imported. (Face needs face tracking, which Pocket hasn't.) */
enum class ReferenceMode(private val source: String) {
    Canvas(message("Canvas")), Image(message("Image"));

    val label get() = tr(source)
}

/** The modes as the capsule lists them: Face last, shown but not chosen. */
val REFERENCE_MODES by localized { listOf(tr("Canvas"), tr("Image"), tr("Face")) }

/** The window's own colours: the light ones as measured, the dark ones the tablet's Reference window's. */
data class ReferenceColors(
    val bar: Color,
    val track: Color,
    val close: Color,
    val closeInk: Color,
    val title: Color,
    val label: Color,
    val picture: Color,
    val importFill: Color,
    val importInk: Color,
)

val ReferenceLight = ReferenceColors(
    bar = Color(0xFFECECEC), track = Color(0xFFDFDFDF), close = Color(0xFFFEFEFE), closeInk = Color(0xFF000000), title = Color(0xFF000000),
    label = Color(0xFF393939), picture = Color(0xFFFEFEFE), importFill = Color(0xFFEFEFEF), importInk = Color(0xFF3D3D3D),
)

val ReferenceDark = ReferenceColors(
    bar = Color(0xDE1E1E1E), track = Color(0x17FFFFFF), close = Color(0x94181818), closeInk = Color(0xFFA5A5A5), title = Color(0xFFC5C5C5),
    label = Color(0xFFC5C5C5), picture = Color(0xFF333333), importFill = Color(0xFF4D4D4D), importInk = Color(0xFFAAAAAA),
)

@Composable
fun referenceColors(): ReferenceColors = if (LocalPocketColors.current.light) ReferenceLight else ReferenceDark

/**
 * The artwork's Reference window (Actions › Canvas › Reference): the whole canvas as it is, or a
 * picture imported, floating over the canvas. The artwork keeps it (the core): whether it shows,
 * where, its size, what it shows and its picture. [index] 0 is the artwork's own; those after it
 * are opened besides it while a plugin lets several be open (the `reference_windows` hook).
 */
class PocketReference(private val scope: CoroutineScope, private val app: Application, val index: Int = 0) {
    private var session: CanvasSession? = null

    var on by mutableStateOf(false)
        private set
    var mode by mutableStateOf(ReferenceMode.Canvas)
        private set

    /** The whole canvas as it is, kept up to date while the window shows it; [canvasWhole]: at its own size. */
    var canvas by mutableStateOf<ImageBitmap?>(null)
        private set
    var canvasWhole by mutableStateOf(false)
        private set

    /** The picture imported, held while the window shows; being read from the artwork. */
    var image by mutableStateOf<ImageBitmap?>(null)
        private set
    var readingPicture by mutableStateOf(false)
        private set

    /** How the canvas and the picture sit in the window, each zoomed and moved on its own. */
    var canvasView by mutableStateOf(ReferenceView(1f, 0f, 0f))
        private set
    var imageView by mutableStateOf(ReferenceView(1f, 0f, 0f))
        private set

    /** Where the window is, points (null: not yet placed), and its size (width, and its picture's height between the bars). */
    var at by mutableStateOf<Offset?>(null)
        private set
    var size by mutableStateOf(Size(ReferenceSize.FirstWidth.value, 203f))
        private set
    var barsHidden by mutableStateOf(false)
        private set

    private var first = Size(ReferenceSize.FirstWidth.value, 203f)

    /** The screen it was last laid out on, points, and its pixels to a point. */
    private var room by mutableStateOf<Size?>(null)
    private var density = 1f

    private var job: Job? = null
    private var stale = false
    private var pictureJob: Job? = null
    private var readSide = 0

    /** The size the window shows at: as sized, within the window's least and most and the screen (the core's). */
    val shown: Size get() = fitted(size)

    private fun fitted(s: Size): Size {
        val r = room ?: return s
        val f = io.github.artcraftandroid.procraft.core.referenceWindowSize(s.width, s.height, r.width, r.height)
        return Size(f.width, f.height)
    }

    /** The window's height, bars and all, points. */
    val tall: Float get() = shown.height + REFERENCE_BARS.value

    private fun onScreen(p: Offset): Offset {
        val r = room ?: return p
        val s = shown
        val f = io.github.artcraftandroid.procraft.core.referenceWindowFitted(p.x, p.y, s.width, s.height + REFERENCE_BARS.value, r.width, r.height)
        return Offset(f.x, f.y)
    }

    /** The artwork [s] opened: the window as it left it. */
    fun open(s: CanvasSession) {
        forget()
        session = s
        val info = s.info()
        first = referenceFirstSize(info.width.toInt(), info.height.toInt())
        size = first
        val w = runCatching { s.referenceWindowAt(index.toUInt()) }.getOrNull() ?: return
        mode = if (w.shows == ReferenceShows.IMAGE) ReferenceMode.Image else ReferenceMode.Canvas
        if (w.sized) size = Size(w.width, w.height)
        if (w.placed) at = Offset(w.x, w.y)
        canvasView = w.canvasView
        imageView = w.imageView
        on = w.shown
        readPicture()
        refresh()
    }

    /** The artwork closed: nothing of its window stays for the next. */
    fun close() {
        forget()
        session = null
    }

    private fun forget() {
        job?.cancel()
        pictureJob?.cancel()
        stale = false
        readingPicture = false
        on = false
        mode = ReferenceMode.Canvas
        canvas = null
        canvasWhole = false
        image = null
        canvasView = ReferenceView(1f, 0f, 0f)
        imageView = ReferenceView(1f, 0f, 0f)
        at = null
        barsHidden = false
        readSide = 0
        size = first
    }

    /** The window as it now is, as the artwork keeps it. */
    fun state(): ReferenceWindowState {
        val p = at
        return ReferenceWindowState(
            shown = on,
            shows = if (mode == ReferenceMode.Image) ReferenceShows.IMAGE else ReferenceShows.CANVAS,
            sized = size != first,
            width = size.width,
            height = size.height,
            placed = p != null,
            x = p?.x ?: 0f,
            y = p?.y ?: 0f,
            canvasView = canvasView,
            imageView = imageView,
        )
    }

    /** The window as it now is, kept with the artwork. */
    private fun keep() {
        session?.setReferenceWindowAt(index.toUInt(), state())
    }

    /** Reference turned on or off (the switch, or the window's close button). */
    fun changeOn(on: Boolean) {
        this.on = on
        if (!on) {
            pictureJob?.cancel()
            readingPicture = false
            image = null
        }
        keep()
        if (on) {
            readPicture()
            refresh()
        }
    }

    fun changeMode(m: ReferenceMode) {
        mode = m
        keep()
        refresh()
    }

    /**
     * Laid out on a screen [width] × [height] points ([density] pixels a point): the first time 18 in
     * from the left and above the bottom; then where it was put, all of it on the screen.
     */
    fun place(width: Float, height: Float, density: Float) {
        val sharper = this.density != density || room == null
        this.density = density
        val r = Size(width, height)
        if (room != r) room = r
        // (the canvas read before the screen was known, read again at the screen's own sharpness)
        if (sharper) refresh()
        val p = at
        if (p == null) {
            at = referenceFirstPlace(height, tall)
            return
        }
        val fit = onScreen(p)
        if (fit != p) at = fit
    }

    /** Dragged by its top bar [dx], [dy] points. */
    fun move(dx: Float, dy: Float) {
        val p = at ?: return
        at = onScreen(Offset(p.x + dx, p.y + dy))
        keep()
    }

    /** A size handle dragged [dx], [dy] points; from the left one the window's left edge moves. */
    fun resize(dx: Float, dy: Float, fromLeft: Boolean) {
        val old = shown
        val new = fitted(Size(old.width + if (fromLeft) -dx else dx, old.height + dy))
        val p = at
        if (fromLeft && p != null) at = Offset(p.x + old.width - new.width, p.y)
        size = new
        at?.let { at = onScreen(it) }
        keep()
        sharpen()
    }

    /** A tap on the picture: the bars slide away, or back. */
    fun toggleBars() {
        barsHidden = !barsHidden
    }

    /** Two taps: the picture fits the window again, the bars out of the way. */
    fun fit() {
        val whole = ReferenceView(1f, 0f, 0f)
        if (mode == ReferenceMode.Image) imageView = whole else canvasView = whole
        barsHidden = true
        keep()
    }

    /** Two fingers moved from [from] to [to] (pixels in the window), [spread] times as far apart: the picture follows them. */
    fun pinch(sizes: ReferenceSizes, from: Offset, to: Offset, spread: Float) {
        val image = mode == ReferenceMode.Image
        val next = io.github.artcraftandroid.procraft.core.referenceViewPinched(if (image) imageView else canvasView, sizes, from.x, from.y, to.x, to.y, spread)
        if (image) imageView = next else canvasView = next
        keep()
        sharpen()
    }

    /** Clear: the picture imported goes. */
    fun clear() {
        pictureJob?.cancel()
        readingPicture = false
        image = null
        imageView = ReferenceView(1f, 0f, 0f)
        session?.clearReferencePictureAt(index.toUInt())
        keep()
    }

    /** A picture picked to import: shown, and kept with the artwork as a PNG, whatever kind of file it was. */
    fun importPicture(uri: android.net.Uri, failed: () -> Unit) {
        val s = session ?: return
        scope.launch {
            val picture = withContext(Dispatchers.IO) {
                runCatching {
                    windowPicture { o -> app.contentResolver.openInputStream(uri)?.use { BitmapFactory.decodeStream(it, null, o) } }?.upright(pictureTurn { app.contentResolver.openInputStream(uri) })
                }.getOrNull()
            }
            if (picture == null) {
                failed()
                return@launch
            }
            if (session !== s) return@launch
            pictureJob?.cancel()
            readingPicture = false
            image = picture.asImageBitmap()
            imageView = ReferenceView(1f, 0f, 0f)
            keep()
            withContext(Dispatchers.IO) {
                val png = java.io.ByteArrayOutputStream()
                if (picture.compress(Bitmap.CompressFormat.PNG, 100, png)) runCatching { s.setReferencePictureAt(index.toUInt(), png.toByteArray()) }.onFailure { Log.e(TAG, "keeping the reference picture", it) }
            }
        }
    }

    /** The picture imported read from the artwork, while the window shows and has none yet. */
    private fun readPicture() {
        val s = session ?: return
        if (!on || image != null || pictureJob?.isActive == true) return
        readingPicture = true
        pictureJob = scope.launch {
            val picture = withContext(Dispatchers.IO) {
                runCatching { s.referencePictureAt(index.toUInt())?.let { png -> windowPicture { o -> BitmapFactory.decodeByteArray(png, 0, png.size, o) } } }.getOrNull()
            }
            if (picture != null && session === s && on) image = picture.asImageBitmap()
            readingPicture = false
        }
    }

    /** The side to read the canvas at: a pixel of it for each of the screen it covers, zoomed as it is (the core's). */
    private fun canvasSide(s: CanvasSession): Int {
        val w = shown
        val info = s.info()
        return io.github.artcraftandroid.procraft.core.referenceCanvasSide(
            w.width * density, (w.height + REFERENCE_BARS.value) * density, canvasView.zoom, info.width, info.height,
        ).toInt()
    }

    /** The canvas read again when the window, zoomed or sized, shows it at another size than it was read at. */
    private fun sharpen() {
        val s = session ?: return
        if (on && mode == ReferenceMode.Canvas && readSide != 0 && canvasSide(s) != readSide) refresh()
    }

    /** Reads the canvas again for the window, at most every so often while changes come. */
    fun refresh() {
        if (!on || mode != ReferenceMode.Canvas) return
        if (job?.isActive == true) {
            stale = true
            return
        }
        val s = session ?: return
        job = scope.launch {
            do {
                stale = false
                val side = canvasSide(s)
                val made = withContext(Dispatchers.Default) {
                    runCatching { s.referenceCanvas(side.toUInt()) }.getOrNull()?.let { t -> t.toImageBitmap()?.let { it to (t.width == s.info().width) } }
                }
                if (made != null && session === s) {
                    canvas = made.first
                    canvasWhole = made.second
                    readSide = side
                }
                delay(REFRESH_MS)
            } while (stale)
        }
    }

    private companion object {
        const val TAG = "ProCraftPocket"
        const val REFRESH_MS = 300L
    }
}

/** The Reference windows over the canvas: the artwork's own while Reference is on, then those opened besides it. */
@Composable
fun BoxWithConstraintsScope.ReferenceWindow(vm: PocketViewModel) {
    for (w in vm.references) key(w) { ReferenceWindowOf(vm, w) }
}

/**
 * A Reference window [w] over the canvas, while it shows: its title and close button on its top
 * bar (which drags it), the canvas or the picture under its bars, Canvas / Image / Face along its
 * bottom bar, and handles at its bottom corners that size it. While a plugin lets more be open, +
 * beside Close opens another.
 */
@Composable
private fun BoxWithConstraintsScope.ReferenceWindowOf(vm: PocketViewModel, w: PocketReference) {
    if (!w.on) return
    val k = referenceColors()
    val c = LocalPocketColors.current
    val density = LocalDensity.current
    val roomW = maxWidth.value
    val roomH = (maxHeight - footButtons()).value
    SideEffect { w.place(roomW, roomH, density.density) }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        uri?.let { w.importPicture(it) { vm.say(tr("Import"), tr("This picture can't be opened")) } }
    }
    fun importImage() {
        runCatching { pick.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) }
    }
    val shown = w.shown
    val width = shown.width.dp
    val tall = w.tall.dp
    val at = w.at ?: referenceFirstPlace(roomH, w.tall)
    val (x, y) = at.x.dp to at.y.dp
    val s = ReferenceSize
    val shape = SmoothCornerShape(s.Corner)
    val topBar = referenceTopBar(w.mode)
    val barsShown by animateFloatAsState(if (w.barsHidden) 0f else 1f, tween(BARS_SLIDE_MS), label = "reference bars")
    val picture = if (w.mode == ReferenceMode.Image) w.image else w.canvas
    Box(Modifier.offset(x, y).size(width, tall).shadow(18.dp, shape).clip(shape).background(k.picture)) {
        // the picture, the whole window's, under the bars
        val area = remember { arrayOfNulls<LayoutCoordinates>(1) }
        Box(
            Modifier.fillMaxSize().clipToBounds().onGloballyPositioned { area[0] = it }
                .pointerInput(picture, w.mode) { pictureGestures(vm, w, picture) { p -> area[0]?.takeIf { it.isAttached }?.localToRoot(p) ?: p } },
            contentAlignment = Alignment.Center,
        ) {
            if (picture != null) {
                val view = if (w.mode == ReferenceMode.Image) w.imageView else w.canvasView
                Canvas(Modifier.fillMaxSize()) {
                    val r = io.github.artcraftandroid.procraft.core.referencePictureRect(view, ReferenceSizes(size.width, size.height, picture.width.toFloat(), picture.height.toFloat()))
                    if (r.size < 4) return@Canvas
                    // the canvas's pixels crisp from 100%, as on the canvas
                    val crisp = w.mode == ReferenceMode.Canvas && w.canvasWhole && r[2] >= picture.width * 0.999f
                    drawImage(
                        picture,
                        dstOffset = IntOffset(r[0].roundToInt(), r[1].roundToInt()),
                        dstSize = IntSize(r[2].roundToInt(), r[3].roundToInt()),
                        filterQuality = if (crisp) FilterQuality.None else FilterQuality.Low,
                    )
                }
            }
            if (w.mode == ReferenceMode.Image && w.image == null && !w.readingPicture) {
                Row(
                    Modifier.size(s.ImportWidth, s.ImportHeight).clip(CircleShape).background(k.importFill).clickable { importImage() },
                    horizontalArrangement = androidx.compose.foundation.layout.Arrangement.Center,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Icon(PcIcons.MenuPhoto, null, Modifier.size(s.ImportGlyph), tint = k.title)
                    Text(tr("Import image"), Modifier.padding(start = 3.dp), color = k.importInk, fontSize = 17.sp, maxLines = 1)
                }
            }
        }
        // the top bar: the title (and in Image mode Clear and Import), close; a drag on it moves the window
        Box(
            Modifier.offset { IntOffset(0, (-topBar.toPx() * (1f - barsShown)).roundToInt()) }.fillMaxWidth().height(topBar).background(k.bar)
                .pointerInput(Unit) {
                    detectDragGestures { change, amount ->
                        change.consume()
                        w.move(amount.x / density.density, amount.y / density.density)
                    }
                },
        ) {
            Text(tr("Reference"), Modifier.padding(start = s.TitleX).paddingFromBaseline(top = s.TitleBaseline), color = k.title, fontSize = 22.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1)
            if (w.mode == ReferenceMode.Image) {
                // (offset, not padded, and tapped only on the word: Import's box doesn't cover Clear)
                Text(tr("Clear"), Modifier.offset(x = s.TitleX).paddingFromBaseline(top = s.ButtonsBaseline).clickable { w.clear() }, color = k.title, fontSize = 16.sp, maxLines = 1)
                Text(tr("Import"), Modifier.offset(x = s.ImportX).paddingFromBaseline(top = s.ButtonsBaseline).clickable { importImage() }, color = k.title, fontSize = 16.sp, maxLines = 1)
            }
            Box(
                Modifier.align(Alignment.TopEnd).padding(top = s.CloseMid - s.Close / 2, end = s.CloseEnd).size(s.Close)
                    .shadow(4.dp, CircleShape).clip(CircleShape).background(k.close).clickable { vm.closeReference(w) },
                contentAlignment = Alignment.Center,
            ) {
                Icon(PcIcons.Cross, tr("Close"), Modifier.size(s.CloseGlyph), tint = k.closeInk)
            }
            // another window, while a plugin lets more be open
            if (vm.references.size < vm.referenceWindowsAllowed) {
                Box(
                    Modifier.align(Alignment.TopEnd).padding(top = s.CloseMid - s.Close / 2, end = s.CloseEnd + s.Close + s.PlusGap).size(s.Close)
                        .shadow(4.dp, CircleShape).clip(CircleShape).background(k.close).clickable { vm.addReference(w) },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(PcIcons.Add, tr("Another reference window"), Modifier.size(s.CloseGlyph), tint = k.closeInk)
                }
            }
        }
        // the bottom bar: Canvas, Image and Face (shown, not chosen: no face tracking)
        Box(
            Modifier.align(Alignment.BottomStart).offset { IntOffset(0, ((s.BottomBar.toPx() + 1f) * (1f - barsShown)).roundToInt()) }
                .fillMaxWidth().height(s.BottomBar).background(k.bar).pointerInput(Unit) { awaitEachGesture { awaitFirstDown(requireUnconsumed = false).consume() } },
        ) {
            val track = referenceTrackWidth(REFERENCE_MODES.size)
            Box(Modifier.align(Alignment.TopCenter).padding(top = s.TrackTop).size(track, s.TrackHeight).clip(CircleShape).background(k.track)) {
                REFERENCE_MODES.forEachIndexed { i, label ->
                    val mode = ReferenceMode.entries.getOrNull(i)
                    val chosen = mode != null && w.mode == mode
                    Box(
                        Modifier.offset(referenceSegmentX(i), s.TrackPad).width(s.Segment).fillMaxHeight().padding(bottom = s.TrackPad * 2).clip(CircleShape)
                            .background(if (chosen) c.accent else Color.Transparent)
                            .clickable(enabled = mode != null) { mode?.let(w::changeMode) },
                        contentAlignment = Alignment.Center,
                    ) {
                        Text(label, color = if (chosen) c.onAccent else k.label.copy(alpha = if (mode == null) 0.4f else 1f), fontSize = 15.sp, maxLines = 1)
                    }
                }
            }
        }
    }
    // the size handles, unseen
    referenceHandles(x, y, width, tall).forEachIndexed { i, (hx, hy) ->
        Box(
            Modifier.offset(hx, hy).size(s.Handle).pointerInput(i) {
                detectDragGestures { change, amount ->
                    change.consume()
                    w.resize(amount.x / density.density, amount.y / density.density, fromLeft = i == 0)
                }
            },
        )
    }
}

/** How long the window's bars take to slide away and back. */
private const val BARS_SLIDE_MS = 200

/**
 * Touches on the window's [picture] (none: an empty window): a tap hides the bars or brings them
 * back, two fit the picture; a finger held still for the eyedropper's delay picks a colour from it,
 * following the finger until it lets go; a finger moves it, two zoom it. [toRoot] turns a point in
 * the window into one on the screen, for the eyedropper's ring.
 */
private suspend fun PointerInputScope.pictureGestures(vm: PocketViewModel, w: PocketReference, picture: ImageBitmap?, toRoot: (Offset) -> Offset) {
    awaitEachGesture {
        val first = awaitFirstDown(requireUnconsumed = false)
        first.consume()
        val sizes = picture?.let { ReferenceSizes(size.width.toFloat(), size.height.toFloat(), it.width.toFloat(), it.height.toFloat()) }
        val hold = if (picture == null) Long.MAX_VALUE else (vm.delays.eyedropper * 1000f).toLong().coerceAtLeast(1L)
        val slop = viewConfiguration.touchSlop
        var fingers = 1
        var moved = false
        val ended = withTimeoutOrNull(hold) {
            while (true) {
                val e = awaitPointerEvent()
                e.changes.forEach { it.consume() }
                val down = e.changes.filter { it.pressed }
                fingers = down.size
                moved = down.size > 1 || down.any { (it.position - first.position).getDistance() > slop }
                if (down.size != 1 || moved) break
            }
            true
        }
        if (ended == null && picture != null && sizes != null) {
            fun pickAt(p: Offset) {
                val view = if (w.mode == ReferenceMode.Image) w.imageView else w.canvasView
                val point = io.github.artcraftandroid.procraft.core.referencePicturePoint(view, sizes, p.x, p.y) ?: return
                val bitmap = picture.asAndroidBitmap()
                val px = point.getOrNull(0)?.toInt()?.coerceIn(0, bitmap.width - 1) ?: return
                val py = point.getOrNull(1)?.toInt()?.coerceIn(0, bitmap.height - 1) ?: return
                val on = toRoot(p)
                vm.showPick(on.x, on.y, bitmap.getPixel(px, py) and 0xFFFFFF)
            }
            pickAt(first.position)
            while (true) {
                val e = awaitPointerEvent()
                e.changes.forEach { it.consume() }
                val finger = e.changes.firstOrNull { it.id == first.id }
                if (finger == null || !finger.pressed) break
                pickAt(finger.position)
            }
            if (vm.picking != null) vm.finishPick()
            return@awaitEachGesture
        }
        // lifted where it landed: a tap, or the first of two
        if (!moved && fingers == 0) {
            val second = withTimeoutOrNull(viewConfiguration.doubleTapTimeoutMillis) { awaitFirstDown(requireUnconsumed = false) }
            second?.consume()
            if (second == null) w.toggleBars() else w.fit()
            return@awaitEachGesture
        }
        // until every finger lets go, they move the picture and two zoom it
        while (fingers > 0) {
            val e = awaitPointerEvent()
            e.changes.forEach { it.consume() }
            val down = e.changes.filter { it.pressed }
            fingers = down.size
            val both = down.filter { it.previousPressed }
            if (both.isEmpty() || sizes == null) continue
            val before = both.fold(Offset.Zero) { a, ch -> a + ch.previousPosition } / both.size.toFloat()
            val after = both.fold(Offset.Zero) { a, ch -> a + ch.position } / both.size.toFloat()
            val apartBefore = both.sumOf { (it.previousPosition - before).getDistance().toDouble() }.toFloat()
            val apartAfter = both.sumOf { (it.position - after).getDistance().toDouble() }.toFloat()
            w.pinch(sizes, before, after, if (apartBefore > 0f) apartAfter / apartBefore else 1f)
        }
    }
}
