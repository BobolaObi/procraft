package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.tr
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Log
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraintsScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.paddingFromBaseline
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.timeLapseFps
import io.github.artcraftandroid.procraft.core.timeLapseSettingNames
import io.github.artcraftandroid.procraft.ui.PcIcons
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import io.github.artcraftandroid.procraft.core.TimeLapse as CoreTimeLapse

/** Time-lapse Replay's bar as measured on a 390 × 844-pt phone. */
object ReplaySize {
    // the bar: 28 in from the sides, 65 tall, 28 above the bottom
    val BarInset = 28.dp
    val BarHeight = 65.dp
    val BarBottom = 28.dp
    val Rim = 1.dp

    /** The title 24 in, its baseline 35 down; the time under it, its baseline 53.3 down. */
    val TextX = 24.dp
    val TitleBaseline = 35.dp
    val TimeBaseline = 53.3.dp

    /** Done: a 37.6-pt disc, its right edge 13.9 in from the bar's, in the bar's middle. */
    val Done = 37.6.dp
    val DoneEnd = 13.9.dp
    val DoneGlyph = 22.dp

    /** The surround's grid: lines 4/3 pt thick every 16. */
    val GridStep = 16.dp
    val GridLine = (4f / 3f).dp
}

/** The bar's place on a [width] × [height] screen. */
fun replayBarFrame(width: Dp, height: Dp): CardFrame =
    CardFrame(ReplaySize.BarInset, height - ReplaySize.BarBottom - ReplaySize.BarHeight, width - ReplaySize.BarInset * 2, ReplaySize.BarHeight)

/** Done's left edge and top on bar [f]. */
fun replayDoneAt(f: CardFrame): Pair<Dp, Dp> =
    f.x + f.width - ReplaySize.DoneEnd - ReplaySize.Done to f.y + (f.height - ReplaySize.Done) / 2

/** The time into the replay at frame [index], [fps] frames a second: hours, minutes, seconds and frames past the second ("00:00:00:05"). */
fun replayTimeText(index: Int, fps: Int): String {
    val per = fps.coerceAtLeast(1)
    val frames = index.coerceAtLeast(0)
    val seconds = frames / per
    return "%02d:%02d:%02d:%02d".format(seconds / 3600, seconds / 60 % 60, seconds % 60, frames % per)
}

/** Replay's colours: the bar's light ones as measured (its card the tool cards'), the dark ones and the surround the tablet's. */
data class ReplayColors(
    val surround: Color,
    val grid: Color,
    val bar: Color,
    val rim: Color,
    val title: Color,
    val time: Color,
    val done: Color,
    val tick: Color,
)

val ReplayLight = ReplayColors(
    surround = Color(0xFFCED1D2), grid = Color(0xFFCACDCE), bar = Color(0xFFECEFF0), rim = Color(0xFFFBFBFB),
    title = Color(0xFF4A4C4D), time = Color(0xFF6E6E70), done = Color(0xFFE7E9EA), tick = Color(0xFF151718),
)

val ReplayDark = ReplayColors(
    surround = Color(0xFF252525), grid = Color(0xFF2E2E2E), bar = CardDark.card, rim = Color(0x33FFFFFF),
    title = CardDark.title, time = CardDark.label, done = CardDark.headCancel, tick = CardDark.cross,
)

@Composable
fun replayColors(): ReplayColors = if (LocalPocketColors.current.light) ReplayLight else ReplayDark

/** What Canvas information's Video page reads of the time-lapse: its length, its size on disk, and its quality, resolution and codec by name. */
data class LapseFacts(val seconds: Long, val bytes: Long, val names: List<String>)

/**
 * The open artwork's time-lapse: a picture of the whole canvas after each change, kept by the core
 * in the artwork's folder (the tablet's own), replayed at its frames a second.
 */
class PocketTimeLapse(private val scope: CoroutineScope) {
    private var core: CoreTimeLapse? = null
    private var session: CanvasSession? = null
    private var job: Job? = null
    private var firstJob: Job? = null
    private var stale = false

    /** Changes are recorded (Actions › Video › Time-lapse Recording), on unless turned off for this artwork. */
    var recording by mutableStateOf(true)
        private set

    /** The artwork [s] in folder [dir] opened: its time-lapse ([made], if it was opened off the app's thread). */
    fun open(s: CanvasSession, dir: String, made: CoreTimeLapse? = null) {
        close()
        session = s
        core = made ?: runCatching { CoreTimeLapse(dir) }.onFailure { Log.e(TAG, "opening the time-lapse", it) }.getOrNull()
        recording = core?.recording() ?: false
    }

    fun close() {
        job?.cancel()
        job = null
        firstJob?.cancel()
        firstJob = null
        stale = false
        core?.let { runCatching { it.close() } }
        core = null
        session = null
    }

    fun changeRecording(on: Boolean) {
        val t = core ?: return
        t.setRecording(on)
        recording = t.recording()
    }

    /** The video's size, quality and codec, kept with the artwork. */
    fun setSettings(s: io.github.artcraftandroid.procraft.core.TimeLapseSettings) {
        core?.setSettings(s)
    }

    /** Frames recorded so far. */
    fun count(): Int = core?.count()?.toInt() ?: 0

    /** The video's size, quality and codec as kept with the artwork; none with no time-lapse open. */
    fun settings(): io.github.artcraftandroid.procraft.core.TimeLapseSettings? = core?.settings()

    /** Frame [i]'s picture, if it is kept as one. */
    fun frame(i: Int): Bitmap? = core?.frameFile(i.toUInt())?.let { f -> runCatching { BitmapFactory.decodeFile(f) }.getOrNull() }

    fun facts(): LapseFacts? {
        val t = core ?: return null
        val fps = timeLapseFps().toLong().coerceAtLeast(1L)
        return LapseFacts(t.count().toLong() / fps, t.bytes().toLong(), timeLapseSettingNames(t.settings()))
    }

    /** The canvas kept as the next frame, one at a time while changes come; a problem keeping it ([told]) is told once. */
    fun record(told: (String) -> Unit) {
        val t = core ?: return
        if (!recording) return
        if (job?.isActive == true) {
            stale = true
            return
        }
        val s = session ?: return
        job = scope.launch {
            do {
                stale = false
                withContext(Dispatchers.Default) {
                    runCatching { s.recordTimeLapse(t) }.onFailure { Log.e(TAG, "a time-lapse frame", it) }
                }
                t.takeProblem()?.let(told)
            } while (stale)
        }
    }

    /**
     * The canvas shown for the first time: a recording with no frame yet starts with it as it is
     * (a new artwork's blank canvas), as the phone's does. The canvas is made a moment after it is
     * shown: it is tried again until it is there, for a few seconds at most.
     */
    fun recordFirst() {
        val t = core ?: return
        val s = session ?: return
        if (!lapseWantsFirstFrame(recording, t.count().toInt())) return
        firstJob?.cancel()
        firstJob = scope.launch {
            repeat(FIRST_FRAME_TRIES) {
                val kept = withContext(Dispatchers.Default) { runCatching { s.recordTimeLapse(t) }.getOrDefault(false) }
                if (kept || t.count().toInt() > 0) return@launch
                delay(FIRST_FRAME_WAIT_MS)
            }
        }
    }

    private companion object {
        const val TAG = "ProCraftPocket"
        const val FIRST_FRAME_TRIES = 40
        const val FIRST_FRAME_WAIT_MS = 100L
    }
}

/** Whether the canvas shown is kept as the recording's first frame: recording, with none kept yet. */
fun lapseWantsFirstFrame(recording: Boolean, count: Int): Boolean = recording && count == 0

/**
 * Time-lapse Replay, over everything: the recording played at its frames a second, each frame
 * fitted to the screen on the canvas's surround; a drag across scrubs through it. The bar at the
 * bottom: its title, the time into it, and Done.
 */
@Composable
fun BoxWithConstraintsScope.TimeLapseReplay(vm: PocketViewModel) {
    val k = replayColors()
    val lapse = vm.timeLapse
    val count = remember { lapse.count() }
    val fps = remember { timeLapseFps().toInt().coerceAtLeast(1) }
    var index by remember { mutableIntStateOf(0) }
    var scrubbing by remember { mutableStateOf(false) }
    var shown by remember { mutableStateOf<ImageBitmap?>(null) }
    BackHandler { vm.replaying = false }
    LaunchedEffect(scrubbing) {
        while (!scrubbing && index < count - 1) {
            delay(1000L / fps)
            index++
        }
    }
    // one read at a time, of the newest frame: frames a read is slower than are skipped
    LaunchedEffect(Unit) {
        snapshotFlow { index }.conflate().collect { i ->
            val image = withContext(Dispatchers.IO) { lapse.frame(i)?.apply { prepareToDraw() }?.asImageBitmap() }
            if (image != null) shown = image
        }
    }
    Box(
        Modifier.fillMaxSize().background(k.surround).drawBehind {
            val step = ReplaySize.GridStep.toPx()
            val line = ReplaySize.GridLine.toPx()
            var x = step / 2f
            while (x < size.width) {
                drawRect(k.grid, Offset(x - line / 2f, 0f), Size(line, size.height))
                x += step
            }
            var y = step / 2f
            while (y < size.height) {
                drawRect(k.grid, Offset(0f, y - line / 2f), Size(size.width, line))
                y += step
            }
        }.pointerInput(count) {
            var start = 0f
            var from = 0
            detectHorizontalDragGestures(
                onDragStart = { start = it.x; from = index; scrubbing = true },
                onHorizontalDrag = { change, _ ->
                    change.consume()
                    val moved = (change.position.x - start) / size.width
                    index = (from + (moved * count).toInt()).coerceIn(0, (count - 1).coerceAtLeast(0))
                },
                onDragEnd = { scrubbing = false },
                onDragCancel = { scrubbing = false },
            )
        },
    ) {
        shown?.let { Image(it, "Time-lapse", Modifier.fillMaxSize(), contentScale = ContentScale.Fit) }
        if (count == 0) Text(tr("Nothing recorded yet"), Modifier.align(Alignment.Center), color = k.time, fontSize = 17.sp)
    }
    val f = replayBarFrame(maxWidth, maxHeight - footButtons())
    Box(
        Modifier.offset(f.x, f.y).size(f.width, f.height).shadow(10.dp, CircleShape).clip(CircleShape).background(k.bar).border(ReplaySize.Rim, k.rim, CircleShape)
            .pointerInput(Unit) { detectTapGestures { } },
    ) {
        Text(tr("Time-lapse Replay"), Modifier.padding(start = ReplaySize.TextX).paddingFromBaseline(top = ReplaySize.TitleBaseline), color = k.title, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
        Text(replayTimeText(index, fps), Modifier.padding(start = ReplaySize.TextX).paddingFromBaseline(top = ReplaySize.TimeBaseline), color = k.time, fontSize = 12.5.sp, maxLines = 1)
    }
    val (dx, dy) = replayDoneAt(f)
    Box(
        Modifier.offset(dx, dy).size(ReplaySize.Done).clip(CircleShape).background(k.done).clickable { vm.replaying = false },
        contentAlignment = Alignment.Center,
    ) {
        Icon(PcIcons.Tick, tr("Done"), Modifier.size(ReplaySize.DoneGlyph), tint = k.tick)
    }
}
