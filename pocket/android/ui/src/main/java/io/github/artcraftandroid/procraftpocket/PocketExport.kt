package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.localized
import io.github.artcraftandroid.procraft.message
import io.github.artcraftandroid.procraft.tr
import android.app.Application
import android.graphics.Bitmap
import android.graphics.Paint
import android.media.MediaFormat
import android.util.Log
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.artcraftandroid.procraft.canvas.VideoWriter
import io.github.artcraftandroid.procraft.core.BrushFileWriting
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.CanvasSessionInterface
import io.github.artcraftandroid.procraft.core.PluginExport
import io.github.artcraftandroid.procraft.core.ThumbnailImage
import io.github.artcraftandroid.procraft.core.exportFpsAt
import io.github.artcraftandroid.procraft.core.exportFpsFraction
import io.github.artcraftandroid.procraft.core.exportFpsLabel
import io.github.artcraftandroid.procraft.core.timeLapseBitsPerPixel
import io.github.artcraftandroid.procraft.core.timeLapseFps
import io.github.artcraftandroid.procraft.core.timeLapsePicks
import io.github.artcraftandroid.procraft.core.timeLapseVideoSize
import io.github.artcraftandroid.procraft.core.timeLapseWipe
import io.github.artcraftandroid.procraft.core.timeLapseWipeBlank
import io.github.artcraftandroid.procraft.ui.PcIcons
import java.io.File
import kotlin.math.roundToInt
import kotlin.math.roundToLong
import kotlin.math.sqrt
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Actions › Share's still exports: Share Image's six, then Share Layers' PDF and PNG files. */
enum class StillExport(private val source: String, val extension: String, val layers: Boolean = false) {
    Package("ProCraft", "procraft"),
    Psd("PSD", "psd"),
    Pdf("PDF", "pdf"),
    Jpeg("JPEG", "jpg"),
    Png("PNG", "png"),
    Tiff("TIFF", "tiff"),

    /** A page for each layer. */
    LayersPdf("PDF", "pdf", layers = true),

    /** A PNG for each layer, in a folder of the artwork's name. */
    LayerPngs(message("PNG Files"), "png", layers = true),
    ;

    /** Whether the PDF quality dialog asks first. */
    val asksQuality: Boolean get() = this == Pdf || this == LayersPdf;

    val label get() = tr(source)
}

/** A switch of an animated export's settings. */
enum class AnimatedSwitch(private val source: String) {
    Dithering(message("Dithering")),
    PerFramePalette(message("Per frame color palette")),
    Transparent(message("Transparent background")),
    ;

    val label get() = tr(source)
}

/**
 * The animated formats Share Layers ends with: each its export screen's title, its file, the
 * switches under its frame rate and whether an alpha threshold slider follows them.
 */
enum class AnimatedFormat(private val source: String, val extension: String, val switches: List<AnimatedSwitch>, val alphaThreshold: Boolean = false) {
    Gif(message("Animated GIF"), "gif", listOf(AnimatedSwitch.Dithering, AnimatedSwitch.PerFramePalette, AnimatedSwitch.Transparent), alphaThreshold = true),
    Apng(message("Animated PNG"), "png", listOf(AnimatedSwitch.Transparent)),
    Mp4(message("Animated MP4"), "mp4", emptyList()),
    Hevc(message("Animated HEVC"), "mp4", listOf(AnimatedSwitch.Transparent)),
    ;

    /** Made a frame at a time by the phone's video encoder, not by the core. */
    val video: Boolean get() = this == Mp4 || this == Hevc

    /**
     * Whether its file can be see-through. A video can't: Android's encoders write no alpha, so
     * HEVC's Transparent background switch stands greyed.
     */
    val writesTransparency: Boolean get() = !video

    val title get() = tr(source)
}

/** A row of Actions › Share: a still export, an animated one, or a file a plugin makes of the artwork. */
sealed class ShareRow(val label: String) {
    class Still(val kind: StillExport) : ShareRow(kind.label)
    class Moving(val format: AnimatedFormat) : ShareRow(format.title)

    /** A file a plugin makes of the artwork's layers of a kind it adds, under the plugin's own name for it. */
    class Plugin(val export: PluginExport) : ShareRow(export.label)

    /** A plugin's artwork as an SVG picture, its shapes kept. */
    class Svg : ShareRow(tr("SVG"))
}

/** Actions › Share: each section's header and its rows. */
val SHARE_SECTIONS: List<Pair<String, List<ShareRow>>> by localized { listOf(
    tr("Share Image") to listOf(StillExport.Package, StillExport.Psd, StillExport.Pdf, StillExport.Jpeg, StillExport.Png, StillExport.Tiff).map { ShareRow.Still(it) },
    tr("Share Layers") to listOf(ShareRow.Still(StillExport.LayersPdf), ShareRow.Still(StillExport.LayerPngs)) + AnimatedFormat.entries.map { ShareRow.Moving(it) },
) }

/**
 * Actions › Share's sections as the open artwork has them: Share Image ends with SVG for a plugin's artwork ([svg]),
 * then the files plugins make of it ([exports]).
 */
fun shareSections(exports: List<PluginExport>, svg: Boolean = false): List<Pair<String, List<ShareRow>>> =
    SHARE_SECTIONS.mapIndexed { i, (header, rows) ->
        header to (if (i == 0) rows + listOfNotNull(ShareRow.Svg().takeIf { svg }) + exports.map { ShareRow.Plugin(it) } else rows)
    }

/** Whether [session] shows a plugin's artwork, which shares as SVG too; not while it fails to say. */
fun exportsSvgOf(session: CanvasSessionInterface?): Boolean = runCatching { session?.exportsSvg() }.getOrNull() == true

/** The files plugins make of [session]'s artwork (of its layers of kinds they add); none while none does, or one fails to say. */
fun pluginExportsOf(session: CanvasSessionInterface?): List<PluginExport> = runCatching { session?.pluginExports() }.getOrNull().orEmpty()

/** The file a plugin's export [e] of an artwork called [name] writes: its name with underscores for spaces, and the plugin's extension. */
fun pluginExportFileName(name: String, e: PluginExport): String = sharedArtworkName(name) + "." + e.extension.trimStart('.').ifEmpty { "bin" }

/** A Share row tapped: a PDF asks its quality first, the other stills and a plugin's file export at once, an animated one opens its screen. */
fun shareRow(vm: PocketViewModel, session: CanvasSession?, row: ShareRow) {
    val s = session ?: return
    when (row) {
        is ShareRow.Still -> if (row.kind.asksQuality) vm.exports.pdfFor = row.kind else vm.exports.shareStill(s, row.kind)
        is ShareRow.Moving -> vm.exports.animated = row.format
        is ShareRow.Plugin -> vm.exports.sharePlugin(s, row.export)
        is ShareRow.Svg -> vm.exports.shareSvg(s)
    }
}

/** The PDF quality dialog's choices: how finely each page's picture is written (JPEG quality, 100 exact). */
enum class PdfQuality(private val source: String, val jpeg: Int) {
    Good(message("Good"), 60), Better(message("Better"), 85), Best(message("Best"), 100);

    val label get() = tr(source)
}

/** An animated export's settings, as its screen shows them; the frame rate as where its slider is (0..1). */
data class AnimatedSettings(
    val fpsAt: Float,
    val webReady: Boolean = false,
    val dither: Boolean = true,
    val perFramePalette: Boolean = false,
    val transparent: Boolean = false,
    val alphaThreshold: Float = 0.5f,
) {
    fun on(s: AnimatedSwitch): Boolean = when (s) {
        AnimatedSwitch.Dithering -> dither
        AnimatedSwitch.PerFramePalette -> perFramePalette
        AnimatedSwitch.Transparent -> transparent
    }

    fun with(s: AnimatedSwitch, on: Boolean): AnimatedSettings = when (s) {
        AnimatedSwitch.Dithering -> copy(dither = on)
        AnimatedSwitch.PerFramePalette -> copy(perFramePalette = on)
        AnimatedSwitch.Transparent -> copy(transparent = on)
    }

    /** Whether [format]'s file leaves the background out. */
    fun transparentFor(format: AnimatedFormat): Boolean = transparent && format.writesTransparency && AnimatedSwitch.Transparent in format.switches

    /** As kept between openings: the six values in order, `;` between. */
    fun encoded(): String = listOf(fpsAt, webReady, dither, perFramePalette, transparent, alphaThreshold).joinToString(";")

    companion object {
        /** [encoded]'s settings back; none if the text isn't six such values (a slider's place kept within 0..1). */
        fun decoded(text: String): AnimatedSettings? {
            val v = text.split(';')
            if (v.size != 6) return null
            fun place(s: String) = s.toFloatOrNull()?.takeIf { it.isFinite() }?.coerceIn(0f, 1f)
            fun flag(s: String) = s.toBooleanStrictOrNull()
            return AnimatedSettings(
                place(v[0]) ?: return null, flag(v[1]) ?: return null, flag(v[2]) ?: return null,
                flag(v[3]) ?: return null, flag(v[4]) ?: return null, place(v[5]) ?: return null,
            )
        }
    }
}

/** A Web Ready animation's longest side, pixels; a video's longest at most. */
const val WEB_READY_SIDE = 480
const val MAX_VIDEO_SIDE = 4096

/** The frame rate an animated export starts at: the artwork's own (Animation Assist's), else 15. */
fun startFps(assistFps: Int?): Float = (assistFps?.takeIf { it > 0 } ?: DEFAULT_EXPORT_FPS).toFloat()

const val DEFAULT_EXPORT_FPS = 15

/** Where the animated exports' settings are kept between openings. */
private const val KEPT_FILE = "pocket_animated_exports"

/** The alpha threshold slider's value: a whole percentage. */
fun thresholdText(value: Float): String = "${(value.coerceIn(0f, 1f) * 100f).roundToInt()}%"

/** The file a still export of an artwork called [name] writes: its name with underscores for spaces, and [kind]'s extension. */
fun stillFileName(name: String, kind: StillExport): String = sharedArtworkName(name) + "." + kind.extension

/** The file an animated export of an artwork called [name] writes. */
fun animatedFileName(name: String, format: AnimatedFormat): String = sharedArtworkName(name) + "." + format.extension

/** [source] drawn on [frame] fitted whole and centred, on white. */
fun fitOnWhite(frame: Bitmap, source: Bitmap, paint: Paint) {
    val (w, h) = frame.width to frame.height
    android.graphics.Canvas(frame).apply {
        drawColor(android.graphics.Color.WHITE)
        val r = fitInside(source.width, source.height, w, h)
        drawBitmap(source, null, android.graphics.Rect(r[0], r[1], r[2], r[3]), paint)
    }
}

/** [source] stretched over the whole of [frame], on white (a time-lapse frame: the video is the canvas's shape, rounded up to 16). */
fun fillFrame(frame: Bitmap, source: Bitmap, paint: Paint) {
    android.graphics.Canvas(frame).apply {
        drawColor(android.graphics.Color.WHITE)
        drawBitmap(source, null, android.graphics.Rect(0, 0, frame.width, frame.height), paint)
    }
}

/**
 * The time-lapse intro's frame into [out] (ARGB, rows of [width]): the finished picture [picture]
 * showing over [blank] (RGB) as much as [shares] says for its column, 0 to 1.
 */
fun wipeOver(picture: IntArray, shares: List<Float>, blank: Int, width: Int, out: IntArray) {
    val (br, bg, bb) = Triple((blank shr 16) and 255, (blank shr 8) and 255, blank and 255)
    val a = FloatArray(width) { x -> shares.getOrElse(x) { 0f } }
    for (i in out.indices) {
        val share = a[i % width]
        val p = picture[i]
        out[i] = when {
            share >= 1f -> p
            share <= 0f -> (0xFF shl 24) or (br shl 16) or (bg shl 8) or bb
            else -> {
                fun mix(from: Int, to: Int) = (from + (to - from) * share).roundToInt().coerceIn(0, 255)
                (0xFF shl 24) or (mix(br, (p shr 16) and 255) shl 16) or (mix(bg, (p shr 8) and 255) shl 8) or mix(bb, p and 255)
            }
        }
    }
}

/** A [sw] × [sh] picture fitted whole inside [w] × [h], centred: its left, top, right and bottom. */
fun fitInside(sw: Int, sh: Int, w: Int, h: Int): IntArray {
    if (sw <= 0 || sh <= 0) return intArrayOf(0, 0, w, h)
    val s = minOf(w / sw.toFloat(), h / sh.toFloat())
    val dw = (sw * s).roundToInt().coerceIn(1, w)
    val dh = (sh * s).roundToInt().coerceIn(1, h)
    val x = (w - dw) / 2
    val y = (h - dh) / 2
    return intArrayOf(x, y, x + dw, y + dh)
}

/** How long a preview frame shows at [fps], milliseconds (a frame a screen refresh at most). */
fun previewFrameMs(fps: Float): Long = (1000f / fps.coerceIn(0.1f, 60f)).roundToLong().coerceAtLeast(16L)

/** The longest side the preview draws [count] frames at for a [sidePx] box: all of them within [PREVIEW_BYTES]. */
fun previewSide(sidePx: Int, count: Int): Int {
    val most = sqrt(PREVIEW_BYTES / 4.0 / count.coerceAtLeast(1)).toInt()
    return minOf(sidePx, most).coerceAtLeast(1)
}

/** What the preview's frames may take, bytes. */
const val PREVIEW_BYTES = 96L shl 20

/** The share screens' sizes as measured on the phone (390 × 844, the full sheet's top at 42). */
object ExportSize {
    // the animated export screen, under the full sheet's top
    val TitleX = 24.dp
    val TitleTop = 22.dp
    val TitleSize = 26f
    val ButtonsTop = 6.dp
    val CancelSide = 45.dp
    val ExportWidth = 44.dp
    val ExportHeight = 45.dp

    /** From the screen's right side: Export's right 24 in, Cancel's 81 (13 between them). */
    val ExportRight = 24.dp
    val CancelRight = 81.dp
    val PreviewTop = 75.dp
    val PreviewGap = 7.dp

    /** The least a preview keeps of a short screen (the settings then scroll). */
    val PreviewLeast = 160.dp

    // the settings, from their top (x 8, 374 wide), ending 34 above the screen's foot
    val SettingsX = 8.dp
    val SettingsWidth = 374.dp
    val SettingsFoot = 34.dp
    val SegmentInset = 10.dp
    val SegmentHeight = 34.dp
    val FpsTop = 46.dp
    val SliderRowHeight = 55.dp

    /** A slider row's label and track, in from the settings' sides. */
    val SliderInset = 18.dp
    val SliderLabelCentre = 16.dp
    val SliderTrackCentre = 38.dp
    val SwitchTop = 118.dp
    val SwitchPitch = 52.dp
    val SwitchWidth = 63.dp
    val SwitchHeight = 29.dp
    val SwitchRight = 14.dp
    val LabelX = 16.dp
    val AlphaGap = 17.dp
    val SwitchFoot = 6.dp

    // the PDF quality dialog
    val PdfWidth = 320.dp
    val PdfHeight = 274.dp
    val PdfTitleCentre = 35.dp
    val PdfButtonsTop = 91.dp
    val PdfButtonPitch = 60.dp
    val PdfButtonWidth = 288.dp
    val PdfButtonHeight = 48.dp

    // the Exporting card
    val CardWidth = 358.dp
    val CardHeight = 256.dp
    val CardTitleCentre = 41.dp
    val DiscTop = 93.dp
    val Disc = 76.dp

    /**
     * A time-lapse's mark in the disc's place: an open blue ring 78 across (its top where the disc's
     * is, its middle 1 lower), 4 thick, #177ED9 on the light card (a07); what is made fills it as a
     * pie, 4 in from the ring.
     */
    val Ring = 78.dp
    val RingStroke = 4.dp
    val RingLight = Color(0xFF177ED9)
    val RingPieGap = 4.dp
    val CancelTop = 192.dp
    val CancelWidth = 326.dp
    val CancelHeight = 48.dp
    val Corner = 34.dp
}

/** How tall [format]'s settings stand: the size, the frame rate, its switches and the alpha threshold. */
fun animatedSettingsHeight(format: AnimatedFormat): Dp {
    val s = ExportSize
    val n = format.switches.size
    val lastSwitchFoot = s.SwitchTop + s.SwitchPitch * (n - 1) + s.SwitchHeight
    return when {
        format.alphaThreshold -> lastSwitchFoot + s.AlphaGap + s.SliderRowHeight
        n > 0 -> lastSwitchFoot + s.SwitchFoot
        else -> s.FpsTop + s.SliderRowHeight
    }
}

/** Where an animated export screen's preview and settings stand. */
data class ExportFrame(val preview: CardFrame, val settings: CardFrame)

/**
 * The animated export screen on a [width] × [height] screen whose full sheet's top is [top] and
 * whose foot keeps [foot] clear, for a canvas [aspect] wide to its height. Upright, the settings
 * sit at the foot ([format]'s height, as wide as the screen less their margins) and the preview
 * fills the height above them, as wide as the canvas makes it, in the middle (wider than the
 * screen, its sides go off it). Turned, the settings stand at the right, measured wide, and the
 * preview fits the rest.
 */
fun animatedExportFrame(
    width: Dp,
    height: Dp,
    top: Dp,
    foot: Dp,
    format: AnimatedFormat,
    aspect: Float,
    turned: Boolean = false,
    safeStart: Dp = 0.dp,
    safeEnd: Dp = 0.dp,
): ExportFrame {
    val s = ExportSize
    val a = if (aspect.isFinite() && aspect > 0f) aspect else 1f
    val previewTop = top + s.PreviewTop
    val bottom = height - maxOf(foot, s.SettingsFoot)
    if (turned) {
        val x = width - safeEnd - s.SettingsX - s.SettingsWidth
        val settings = CardFrame(x, previewTop, s.SettingsWidth, (bottom - previewTop).coerceAtLeast(0.dp))
        val left = safeStart + s.SettingsX
        val boxW = (x - s.SettingsX - left).coerceAtLeast(1.dp)
        val boxH = settings.height.coerceAtLeast(1.dp)
        val (w, h) = if (boxW / boxH > a) boxH * a to boxH else boxW to boxW / a
        return ExportFrame(CardFrame(left + (boxW - w) / 2, previewTop + (boxH - h) / 2, w, h), settings)
    }
    val wanted = animatedSettingsHeight(format)
    val room = (bottom - previewTop - s.PreviewGap - s.PreviewLeast).coerceAtLeast(0.dp)
    val shown = minOf(wanted, room)
    val settings = CardFrame(s.SettingsX, bottom - shown, stretched(s.SettingsWidth, width - PocketSize.ReferenceWidth), shown)
    val h = (settings.y - s.PreviewGap - previewTop).coerceAtLeast(1.dp)
    val w = h * a
    return ExportFrame(CardFrame((width - w) / 2, previewTop, w, h), settings)
}

/** A frame the core drew (straight RGBA) as a bitmap. */
fun straightBitmap(t: ThumbnailImage): Bitmap? {
    val w = t.width.toInt()
    val h = t.height.toInt()
    if (w <= 0 || h <= 0 || t.rgba.size < w * h * 4) return null
    val argb = IntArray(w * h) { i ->
        val o = i * 4
        ((t.rgba[o + 3].toInt() and 255) shl 24) or ((t.rgba[o].toInt() and 255) shl 16) or
            ((t.rgba[o + 1].toInt() and 255) shl 8) or (t.rgba[o + 2].toInt() and 255)
    }
    return Bitmap.createBitmap(argb, w, h, Bitmap.Config.ARGB_8888)
}

/**
 * Actions › Share's exports of the open artwork, one at a time: the Exporting card shows how far
 * it has come ([progress]) and its Cancel stops it, nothing then shared. What is made goes to the
 * app the user picks. Also what is open of Share: the PDF quality dialog ([pdfFor]) and an
 * animated export's screen ([animated]).
 */
class PocketExports(private val scope: CoroutineScope, private val app: Application, private val say: (String, String) -> Unit) {
    /** How far the export under way has come (0..1), for the Exporting card; null when none shows. */
    var progress by mutableStateOf<Float?>(null)
        private set

    /** Told of each time-lapse video made, its file and the artwork's name, off the main thread (the plugins' folders hear of it). */
    var timeLapseMade: (path: String, name: String) -> Unit = { _, _ -> }

    /** The open artwork's folder; null with none open. */
    var dirOf: () -> String? = { null }

    /** The export under way shows the open ring (a time-lapse video), not the disc. */
    var ring by mutableStateOf(false)
        private set

    /** The export the PDF quality dialog asks for, while it is open. */
    var pdfFor by mutableStateOf<StillExport?>(null)

    /** The animated export whose screen is open, if one is. */
    var animated by mutableStateOf<AnimatedFormat?>(null)

    /** Each animated format's settings as its screen was last left, for its next opening (and the app's next run). */
    private val kept = app.getSharedPreferences(KEPT_FILE, android.content.Context.MODE_PRIVATE)

    /** [format]'s screen's settings as it opens: as last left, else the first ones at the artwork's own frame rate ([assistFps]). */
    fun settingsFor(format: AnimatedFormat, assistFps: Int?): AnimatedSettings =
        kept.getString(format.name, null)?.let { AnimatedSettings.decoded(it) } ?: AnimatedSettings(fpsAt = exportFpsFraction(startFps(assistFps)))

    /** [format]'s screen left with [settings]. */
    fun keep(format: AnimatedFormat, settings: AnimatedSettings) {
        kept.edit().putString(format.name, settings.encoded()).apply()
    }

    private var job: Job? = null

    /** What stops the export under way (the core's export, or a brush file being written). */
    private var stop: (() -> Unit)? = null

    @Volatile private var cancelled = false

    @Volatile private var videoDone = 0f

    /** Whether an export (or a cancelled one still ending) is under way. */
    val busy: Boolean get() = job?.isActive == true

    /** [kind] of [s] exported and shared ([quality] for a PDF). */
    fun shareStill(s: CanvasSession, kind: StillExport, quality: PdfQuality = PdfQuality.Best) {
        pdfFor = null
        run(s, kind.label, { s.exportProgress() }) { folder -> writeStill(s, kind, quality.jpeg, folder) }
    }

    /** The file plugin export [e] makes of [s], shared as the kind of file the plugin says it is. */
    fun sharePlugin(s: CanvasSession, e: PluginExport) {
        run(s, e.label, { s.exportProgress() }, mime = e.mime) { folder ->
            listOf(File(folder, pluginExportFileName(s.name(), e)).also { s.exportPlugin(e.key, it.path) })
        }
    }

    /** [s], a plugin's artwork, written as an SVG picture (its shapes kept) and shared as one. */
    fun shareSvg(s: CanvasSession) {
        run(s, tr("SVG"), { s.exportProgress() }, mime = "image/svg+xml") { folder -> // i18n: literal
            listOf(File(folder, sharedArtworkName(s.name()) + ".svg").also { s.exportSvg(it.path) }) // i18n: literal
        }
    }

    /** [format] of [s] with [settings] exported and shared; its screen closes once it is made. */
    fun shareAnimation(s: CanvasSession, format: AnimatedFormat, settings: AnimatedSettings) {
        videoDone = 0f
        run(s, format.title, { if (format.video) videoDone else s.exportProgress() }, onMade = { animated = null }) { folder ->
            listOfNotNull(writeAnimation(s, format, settings, folder))
        }
    }

    /** [s]'s time-lapse [lapse] as an MP4, opening with its intro: all of it, or [seconds] long; shared once made. */
    fun shareTimeLapse(s: CanvasSession, lapse: PocketTimeLapse, seconds: Int?) {
        videoDone = 0f
        run(s, "Time-lapse", { videoDone }, ring = true) { folder ->
            listOfNotNull(writeTimeLapse(s, lapse, seconds, folder)?.also { timeLapseMade(it.path, s.name()) })
        }
    }

    /**
     * The brush library in use (called [name]) written to a library file and shared: every set's
     * brushes with their pictures, so it takes a while (a minute for the stock library on the
     * phone), the Exporting card showing how far it has come; its Cancel stops the writing.
     */
    fun shareLibrary(s: CanvasSession, name: String) {
        val writing = BrushFileWriting()
        run(s, name, { writing.progress() }, stop = { writing.cancel() }) { folder ->
            listOf(File(folder, libraryShareName(name)).also { s.writeBrushLibraryFile(it.path, writing) })
        }
    }

    /** Cancel: the card goes at once; what the export still makes is thrown away. */
    fun cancel() {
        if (progress == null) return
        cancelled = true
        progress = null
        stop?.let { runCatching(it) }
    }

    /** The canvas closes: what is open goes and an export under way stops. */
    fun close() {
        cancel()
        pdfFor = null
        animated = null
    }

    private fun run(
        s: CanvasSession,
        what: String,
        progressOf: () -> Float,
        onMade: () -> Unit = {},
        ring: Boolean = false,
        stop: () -> Unit = { s.cancelExport() },
        mime: String? = null,
        work: (File) -> List<File>,
    ) {
        if (busy) {
            say(tr("Share"), tr("the last export is still ending"))
            return
        }
        cancelled = false
        this.stop = stop
        runCatching { s.resetExportProgress() }
        this.ring = ring
        progress = 0f
        job = scope.launch {
            val made = async(Dispatchers.IO) {
                runCatching { work(freshShareFolder(app, "export")) }
                    .onFailure { if (!cancelled) Log.e(TAG, "exporting $what", it) }
                    .getOrDefault(emptyList())
                    .filter { it.length() > 0 }
            }
            while (made.isActive && !cancelled) {
                progress = runCatching(progressOf).getOrDefault(0f).coerceIn(0f, 1f)
                delay(PROGRESS_MS)
            }
            val files = made.await()
            this@PocketExports.stop = null
            if (cancelled) {
                files.forEach { it.delete() }
                return@launch
            }
            progress = null
            if (files.isEmpty()) {
                say(what, tr("couldn't be exported"))
                return@launch
            }
            onMade()
            runCatching { shareFiles(app, files, mime) }.onFailure { say(what, tr("no app can take it")) }
        }
    }

    private fun writeStill(s: CanvasSession, kind: StillExport, quality: Int, folder: File): List<File> {
        val file = File(folder, stillFileName(s.name(), kind))
        when (kind) {
            StillExport.Package -> {
                // (a model's artwork whole: a package would leave the model out)
                val dir = dirOf()
                if (dir != null && io.github.artcraftandroid.procraft.core.holdsModel(dir)) s.exportModelArtwork(dir, file.path)
                else s.exportPackage(file.path, System.nanoTime().toULong(), null)
            }
            StillExport.Psd -> s.exportPsd(file.path)
            StillExport.Pdf -> s.exportPdf(file.path, false, quality.toUByte())
            StillExport.Jpeg -> s.exportJpeg(file.path)
            StillExport.Png -> s.exportPng(file.path)
            StillExport.Tiff -> s.exportTiff(file.path)
            StillExport.LayersPdf -> s.exportPdf(file.path, true, quality.toUByte())
            StillExport.LayerPngs -> {
                val dir = File(folder, sharedArtworkName(s.name())).apply { mkdirs() }
                return s.exportLayerPngs(dir.path).map(::File)
            }
        }
        return listOf(file)
    }

    private fun writeAnimation(s: CanvasSession, format: AnimatedFormat, settings: AnimatedSettings, folder: File): File? {
        val file = File(folder, animatedFileName(s.name(), format))
        val fps = exportFpsAt(settings.fpsAt)
        val side = if (settings.webReady) WEB_READY_SIDE else 0
        val transparent = settings.transparentFor(format)
        when (format) {
            AnimatedFormat.Gif -> s.exportGifThreshold(file.path, side.toUInt(), fps, settings.dither, settings.perFramePalette, transparent, settings.alphaThreshold)
            AnimatedFormat.Apng -> s.exportApng(file.path, side.toUInt(), fps, transparent)
            AnimatedFormat.Mp4, AnimatedFormat.Hevc -> if (!writeVideo(s, format, settings.webReady, fps, file)) return null
        }
        return file
    }

    /** The frames, as they play, through the phone's encoder into an MP4 at [out]: H.264, or HEVC. */
    private fun writeVideo(s: CanvasSession, format: AnimatedFormat, webReady: Boolean, fps: Float, out: File): Boolean {
        val mime = if (format == AnimatedFormat.Hevc) MediaFormat.MIMETYPE_VIDEO_HEVC else MediaFormat.MIMETYPE_VIDEO_AVC
        val info = s.info()
        val (w, h) = VideoWriter.fit(info.width.toInt(), info.height.toInt(), if (webReady) WEB_READY_SIDE else MAX_VIDEO_SIDE, mime) ?: return false
        val order = s.animationPlayOrder()
        if (order.isEmpty()) return false
        val frame = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        val paint = Paint(Paint.FILTER_BITMAP_FLAG)
        return try {
            VideoWriter.write(out, w, h, fps, order.size, mime) { i, pixels ->
                if (cancelled) return@write false
                videoDone = i.toFloat() / order.size
                val picture = s.animationFrame(order[i], false, maxOf(w, h).toUInt())?.let(::straightBitmap) ?: return@write false
                android.graphics.Canvas(frame).drawBitmap(picture, null, android.graphics.Rect(0, 0, w, h), paint)
                picture.recycle()
                frame.getPixels(pixels, 0, w, 0, 0, w, h)
                true
            }
        } finally {
            frame.recycle()
        }
    }

    /**
     * The time-lapse's frames through the phone's encoder into an MP4 named after the artwork, as
     * the phone makes it: the intro first (the finished artwork held, then wiped away from the left
     * to the blank, [timeLapseWipe]), then the frames picked (all, or eased over [seconds]), each
     * filling the frame: the canvas fitted into the setting's size, rounded up to 16
     * ([timeLapseVideoSize]), H.264 where no HEVC encoder takes the size. A frame that can't be
     * read leaves the one before in its place.
     */
    private fun writeTimeLapse(s: CanvasSession, lapse: PocketTimeLapse, seconds: Int?, folder: File): File? {
        val count = lapse.count()
        if (count == 0) return null
        val picks = timeLapsePicks(count.toUInt(), seconds?.toUInt()).map { it.toInt() }
        val intro = LAPSE_INTRO_FRAMES
        val video = lapse.settings() ?: return null
        val info = s.info()
        val (vw, vh) = timeLapseVideoSize(info.width, info.height, video).map { it.toInt() }
        val total = intro + picks.size
        var mime = if (video.hevc) MediaFormat.MIMETYPE_VIDEO_HEVC else MediaFormat.MIMETYPE_VIDEO_AVC
        val fitted = VideoWriter.fit(vw, vh, maxOf(vw, vh), mime, LAPSE_ALIGN)
            ?: VideoWriter.fit(vw, vh, maxOf(vw, vh), MediaFormat.MIMETYPE_VIDEO_AVC, LAPSE_ALIGN)?.also { mime = MediaFormat.MIMETYPE_VIDEO_AVC }
        val (w, h) = fitted ?: return null
        val out = File(folder, animatedFileName(s.name(), AnimatedFormat.Mp4))
        val paint = Paint(Paint.FILTER_BITMAP_FLAG)
        val frame = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888).apply { eraseColor(android.graphics.Color.WHITE) }
        // the intro's picture: the recording's last frame, the finished artwork, filling the frame
        val finished = IntArray(w * h).also { px ->
            val b = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
            b.eraseColor(android.graphics.Color.WHITE)
            lapse.frame(count - 1)?.let { source -> fillFrame(b, source, paint); source.recycle() }
            b.getPixels(px, 0, w, 0, 0, w, h)
            b.recycle()
        }
        val blank = timeLapseWipeBlank().toInt()
        return try {
            // (BT.709 and tagged so, as the phone's time-lapse is)
            val made = VideoWriter.write(out, w, h, timeLapseFps().toFloat(), total, mime, timeLapseBitsPerPixel(video).toInt(), bt709 = true) { n, pixels ->
                if (cancelled) return@write false
                videoDone = n.toFloat() / total
                if (n < intro) {
                    wipeOver(finished, timeLapseWipe(n.toUInt(), w.toUInt()), blank, w, pixels)
                } else {
                    lapse.frame(picks[n - intro])?.let { source -> fillFrame(frame, source, paint); source.recycle() }
                    frame.getPixels(pixels, 0, w, 0, 0, w, h)
                }
                true
            }
            out.takeIf { made }
        } finally {
            frame.recycle()
        }
    }

    private companion object {
        const val TAG = "ProCraftPocket"
        const val PROGRESS_MS = 50L

        /** The intro's frames, the core's (as [timeLapseWipe] counts them). */
        const val LAPSE_INTRO_FRAMES = 50

        /** The time-lapse video's sides, multiples of this (as encoders like them). */
        const val LAPSE_ALIGN = 16
    }
}

/**
 * The share screens' colours, both as measured (dark on the animated HEVC screen, hv1; its slider
 * track not read, the dark panels' own). [label] is a switch's name, [name] a slider's and
 * [value] the slider's value.
 */
data class ExportColors(
    val page: Color,
    val title: Color,
    val cancelDisc: Color,
    val cancelGlyph: Color,
    val segmentTrack: Color,
    val sliderTrack: Color,
    val label: Color,
    val dim: Color,
    val name: Color,
    val value: Color,
)

val ExportLight = ExportColors(
    page = Color(0xFFF1F1F1), title = Color(0xFF000000), cancelDisc = Color(0xFFFFFFFF), cancelGlyph = Color(0xFF000000),
    segmentTrack = Color(0xFFE4E4E4), sliderTrack = Color(0xFFE9E9E9), label = Color(0xFF000000),
    // #F8F8F8 under it reads #3C3C3C
    dim = Color(0xC2000000),
    name = PocketLight.rowText, value = Color(0xFF000000),
)

val ExportDark = ExportColors(
    page = Color(0xFF1F1F1F), title = Color(0xFFC0C0C0), cancelDisc = Color(0xFF1C1C1C), cancelGlyph = Color(0xFFC4C4C4),
    segmentTrack = Color(0xFF353535), sliderTrack = PocketDark.track, label = Color(0xFF7F807F), dim = Color(0xC2000000),
    name = Color(0xFF7F807F), value = Color(0xFFFFFFFF),
)

/**
 * The animated export screen's own dark colours, as measured (hv1): Export a lighter blue disc
 * and Cancel each with a 1-pt rim lit from the upper left (brightest there and at the lower right,
 * faint at the other two diagonals: [diagonalRim]), the preview on black, the
 * chosen segment, slider and switch blue, the other segment's word and the off switch's track.
 */
object AnimatedExportDark {
    val Export = Color(0xFF0090FF)
    /** Export's rim (x002): on the axes, at the upper left and lower right, at the other diagonals. */
    val ExportRim = Color(0xFF00E1FF)
    val ExportRimBright = Color(0xFF00F8FE)
    val ExportRimDim = Color(0xFF00A8FE)
    /** Cancel's rim, its 3 px read outer to inner (#3E/#35/#2C on the axes): the middle one's on the axes, the brightest and the faintest diagonals. */
    val CancelRim = Color(0xFF353535)
    val CancelRimBright = Color(0xFF424242)
    val CancelRimDim = Color(0xFF262626)
    val Preview = Color(0xFF000000)
    val Blue = Color(0xFF0075FD)
    val SegmentLabel = Color(0xFFC0C0C0)
    val SwitchOff = Color(0xFF727276)
}

/** The interface colours the animated export screen's settings draw with: [c] on the light interface; on the dark one its own blue, segment word and off switch ([AnimatedExportDark]). */
fun animatedSettingsColors(c: PocketColors): PocketColors =
    if (c.light) c else c.copy(accent = AnimatedExportDark.Blue, rowText = AnimatedExportDark.SegmentLabel, switchOff = AnimatedExportDark.SwitchOff)

@Composable
fun exportColors(): ExportColors = if (LocalPocketColors.current.light) ExportLight else ExportDark

/** The light animation export page's Export disc: #0086FC as read (a little deeper than the accent). */
val AnimationExportBlue = Color(0xFF0086FC)

/** The "Choose PDF quality" dialog over a shade: Good, Better and Best as blue capsules; a tap outside closes it. */
@Composable
fun PdfQualityDialog(vm: PocketViewModel, session: CanvasSession, kind: StillExport) {
    val c = LocalPocketColors.current
    val k = exportColors()
    val m = menuColors()
    val s = ExportSize
    Box(Modifier.fillMaxSize().background(k.dim).pointerInput(kind) { detectTapGestures { vm.exports.pdfFor = null } }, contentAlignment = Alignment.Center) {
        val shape = SmoothCornerShape(s.Corner)
        Box(Modifier.size(s.PdfWidth, s.PdfHeight).clip(shape).background(m.card).border(1.dp, m.rim, shape).pointerInput(Unit) { detectTapGestures { } }) {
            Row(
                Modifier.fillMaxWidth().height(s.PdfTitleCentre * 2),
                horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(PcIcons.Page, null, Modifier.size(24.dp), tint = c.accent)
                Spacer(Modifier.width(10.dp))
                Text(tr("Choose PDF quality"), color = m.ink, fontSize = 22.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1)
            }
            PdfQuality.entries.forEachIndexed { i, q ->
                Box(
                    Modifier.offset((s.PdfWidth - s.PdfButtonWidth) / 2, s.PdfButtonsTop + s.PdfButtonPitch * i).size(s.PdfButtonWidth, s.PdfButtonHeight)
                        .clip(CircleShape).background(c.accent).clickable { vm.exports.shareStill(session, kind, q) },
                    contentAlignment = Alignment.Center,
                ) {
                    Text(q.label, color = c.onAccent, fontSize = 16.sp, fontWeight = FontWeight.Medium)
                }
            }
        }
    }
}

/** The Exporting card over a shade: the title, a blue disc whose white pie fills as it goes (a time-lapse: an open ring a blue pie fills), and Cancel. */
@Composable
fun ExportingCard(vm: PocketViewModel, done: Float) {
    val c = LocalPocketColors.current
    val k = exportColors()
    val m = menuColors()
    val s = ExportSize
    Box(Modifier.fillMaxSize().background(k.dim).pointerInput(Unit) { detectTapGestures { } }, contentAlignment = Alignment.Center) {
        val shape = SmoothCornerShape(s.Corner)
        Box(Modifier.size(s.CardWidth, s.CardHeight).clip(shape).background(m.card).border(1.dp, m.rim, shape)) {
            Row(
                Modifier.fillMaxWidth().height(s.CardTitleCentre * 2),
                horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(PcIcons.ShareOut, null, Modifier.size(26.dp), tint = c.accent)
                Spacer(Modifier.width(8.dp))
                Text(tr("Exporting"), color = m.ink, fontSize = 22.sp, fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1)
            }
            val accent = c.accent
            if (vm.exports.ring) {
                val blue = if (c.light) s.RingLight else accent
                Canvas(Modifier.offset((s.CardWidth - s.Ring) / 2, s.DiscTop).size(s.Ring)) {
                    val w = s.RingStroke.toPx()
                    val r = size.minDimension / 2f
                    drawCircle(blue, r - w / 2f, style = Stroke(w))
                    val pie = r - w - s.RingPieGap.toPx()
                    if (pie > 0f) drawArc(blue, -90f, 360f * done.coerceIn(0f, 1f), true, Offset(r - pie, r - pie), Size(pie * 2, pie * 2))
                }
            } else Canvas(Modifier.offset((s.CardWidth - s.Disc) / 2, s.DiscTop).size(s.Disc)) {
                drawCircle(accent)
                val r = size.minDimension / 2f
                val inner = r - 6.dp.toPx()
                drawArc(Color.White, -90f, 360f * done.coerceIn(0f, 1f), true, Offset(r - inner, r - inner), Size(inner * 2, inner * 2))
                drawCircle(Color.White, 2.5.dp.toPx())
            }
            Box(
                Modifier.offset((s.CardWidth - s.CancelWidth) / 2, s.CancelTop).size(s.CancelWidth, s.CancelHeight).clip(CircleShape)
                    .background(m.cancel).clickable { vm.exports.cancel() },
                contentAlignment = Alignment.Center,
            ) {
                Text(tr("Cancel"), color = m.ink, fontSize = 17.sp, fontWeight = FontWeight.Medium)
            }
        }
    }
}

/**
 * An animated export's screen (GIF, PNG, MP4, HEVC): the title, Cancel and Export at the top, the
 * frames playing as the file will, and the settings at the foot (Max Resolution | Web Ready, the
 * frame rate, the format's switches and a GIF's alpha threshold).
 */
@Composable
fun AnimatedExportScreen(vm: PocketViewModel, session: CanvasSession, format: AnimatedFormat) {
    val c = LocalPocketColors.current
    val k = exportColors()
    val s = ExportSize
    var settings by remember(format) { mutableStateOf(vm.exports.settingsFor(format, session.animationSettings()?.fps?.toInt())) }
    // left (Cancel, Export, the canvas closing), the settings are kept for the next opening
    val leftWith by androidx.compose.runtime.rememberUpdatedState(settings)
    androidx.compose.runtime.DisposableEffect(format) { onDispose { vm.exports.keep(format, leftWith) } }
    val fps = exportFpsAt(settings.fpsAt)
    val aspect = remember { session.info().let { it.width.toFloat() / it.height.toFloat().coerceAtLeast(1f) } }
    BoxWithConstraints(Modifier.fillMaxSize().background(k.page).clipToBounds().pointerInput(Unit) { detectTapGestures { } }) {
        val safeTop = WindowInsets.statusBars.asPaddingValues().calculateTopPadding()
        val insets = WindowInsets.safeDrawing.asPaddingValues()
        val direction = LocalLayoutDirection.current
        val turned = maxWidth > maxHeight
        val top = sheetTop(Detent.Full, maxHeight, safeTop)
        val f = animatedExportFrame(
            maxWidth, maxHeight, top, insets.calculateBottomPadding(), format, aspect, turned,
            insets.calculateStartPadding(direction), insets.calculateEndPadding(direction),
        )
        val sidePx = with(LocalDensity.current) { maxOf(f.preview.width, f.preview.height).roundToPx() }
        // wider than the screen it keeps its size (unbounded), its sides going off both edges alike
        // on the dark interface the preview stands on black
        val previewGround = if (c.light) Modifier else Modifier.background(AnimatedExportDark.Preview)
        Box(Modifier.wrapContentSize(Alignment.TopStart, unbounded = true).offset(f.preview.x, f.preview.y).size(f.preview.width, f.preview.height).then(previewGround)) {
            AnimatedPreview(session, settings.transparentFor(format), fps, sidePx)
        }
        Text(
            format.title, Modifier.offset(s.TitleX, top + s.TitleTop), color = k.title, fontSize = s.TitleSize.sp,
            fontWeight = FontWeight.Bold, letterSpacing = PocketSize.TitleTracking, maxLines = 1,
        )
        // dark, Cancel and Export each have a rim lit from the upper left
        val d = AnimatedExportDark
        val cancelRim = if (c.light) Modifier else Modifier.border(1.dp, diagonalRim(d.CancelRim, d.CancelRimBright, d.CancelRimDim), CircleShape)
        val exportRim = if (c.light) Modifier else Modifier.border(1.dp, diagonalRim(d.ExportRim, d.ExportRimBright, d.ExportRimDim), CircleShape)
        Box(
            Modifier.offset(maxWidth - s.CancelRight - s.CancelSide, top + s.ButtonsTop).size(s.CancelSide).clip(CircleShape)
                .background(k.cancelDisc).then(cancelRim).clickable { vm.exports.animated = null },
            contentAlignment = Alignment.Center,
        ) {
            Icon(PcIcons.Cross, tr("Cancel"), Modifier.size(22.dp), tint = k.cancelGlyph)
        }
        Box(
            Modifier.offset(maxWidth - s.ExportRight - s.ExportWidth, top + s.ButtonsTop).size(s.ExportWidth, s.ExportHeight).clip(CircleShape)
                .background(if (c.light) AnimationExportBlue else AnimatedExportDark.Export).then(exportRim)
                .clickable(enabled = vm.exports.progress == null) { vm.exports.shareAnimation(session, format, settings) },
            contentAlignment = Alignment.Center,
        ) {
            Icon(PcIcons.DoneTick, tr("Export"), Modifier.size(40.dp), tint = c.onAccent)
        }
        // the settings' blue, segment words and off switches as the dark screen has them
        CompositionLocalProvider(LocalPocketColors provides animatedSettingsColors(c)) {
            Column(Modifier.offset(f.settings.x, f.settings.y).size(f.settings.width, f.settings.height).verticalScroll(rememberScrollState())) {
                AnimatedSettingsColumn(format, settings, fps, f.settings.width, k) { settings = it }
            }
        }
        // what couldn't be made is said over the preview
        MessageBar(vm.message, Modifier.fillMaxWidth().offset(y = top + s.PreviewTop + 8.dp))
    }
}

/** The frames as they play, fitted to the box, one after another at [fps]; drawn at most [sidePx] across. */
@Composable
private fun AnimatedPreview(session: CanvasSession, transparent: Boolean, fps: Float, sidePx: Int) {
    var frames by remember { mutableStateOf<List<ImageBitmap>>(emptyList()) }
    var order by remember { mutableStateOf<List<Int>>(emptyList()) }
    var shown by remember { mutableIntStateOf(0) }
    LaunchedEffect(transparent, sidePx) {
        val (loaded, played) = withContext(Dispatchers.IO) {
            runCatching {
                val count = session.animationFrameCount().toInt()
                val side = previewSide(sidePx, count).toUInt()
                val pictures = List(count) { i -> session.animationFrame(i.toUInt(), transparent, side)?.let(::straightBitmap)?.asImageBitmap() }
                pictures.filterNotNull() to session.animationPlayOrder().map { it.toInt() }
            }.getOrDefault(emptyList<ImageBitmap>() to emptyList())
        }
        frames = loaded
        order = played.filter { it in loaded.indices }.ifEmpty { loaded.indices.toList() }
        shown = 0
    }
    LaunchedEffect(order, fps) {
        while (order.size > 1) {
            delay(previewFrameMs(fps))
            shown = (shown + 1) % order.size
        }
    }
    order.getOrNull(shown)?.let { frames.getOrNull(it) }?.let {
        Image(it, tr("Preview"), Modifier.fillMaxSize(), contentScale = ContentScale.FillBounds)
    }
}

/** The settings, laid out as measured from their top. */
@Composable
private fun AnimatedSettingsColumn(format: AnimatedFormat, settings: AnimatedSettings, fps: Float, width: Dp, k: ExportColors, change: (AnimatedSettings) -> Unit) {
    val s = ExportSize
    Box(Modifier.padding(start = s.SegmentInset)) {
        Segmented(listOf(tr("Max Resolution"), tr("Web Ready")), if (settings.webReady) 1 else 0, width - s.SegmentInset * 2, s.SegmentHeight, k.segmentTrack) {
            change(settings.copy(webReady = it == 1))
        }
    }
    Spacer(Modifier.height(s.FpsTop - s.SegmentHeight))
    ExportSlider(tr("Frames per second"), settings.fpsAt, exportFpsLabel(fps), width, k) { change(settings.copy(fpsAt = it)) }
    format.switches.forEachIndexed { i, sw ->
        Spacer(Modifier.height(if (i == 0) s.SwitchTop - s.FpsTop - s.SliderRowHeight else s.SwitchPitch - s.SwitchHeight))
        val can = sw != AnimatedSwitch.Transparent || format.writesTransparency
        Row(Modifier.width(width).height(s.SwitchHeight), verticalAlignment = Alignment.CenterVertically) {
            Text(sw.label, Modifier.padding(start = s.LabelX).weight(1f), color = k.label, fontSize = 17.sp, maxLines = 1)
            Box(Modifier.padding(end = s.SwitchRight).size(s.SwitchWidth, s.SwitchHeight).alpha(if (can) 1f else 0.4f), contentAlignment = Alignment.Center) {
                PocketSwitch(can && settings.on(sw)) { if (can) change(settings.with(sw, it)) }
            }
        }
    }
    if (format.alphaThreshold) {
        Spacer(Modifier.height(s.AlphaGap))
        ExportSlider(tr("Alpha threshold"), settings.alphaThreshold, thresholdText(settings.alphaThreshold), width, k) { change(settings.copy(alphaThreshold = it)) }
    } else if (format.switches.isNotEmpty()) {
        Spacer(Modifier.height(s.SwitchFoot))
    }
}

/** A slider row of the export settings: its name and value over a thin track, blue up to the thumb. */
@Composable
private fun ExportSlider(name: String, value: Float, text: String, width: Dp, k: ExportColors, onChange: (Float) -> Unit) {
    val c = LocalPocketColors.current
    val s = ExportSize
    val change by rememberUpdatedState(onChange)
    val v = value.coerceIn(0f, 1f)
    Box(Modifier.width(width).height(s.SliderRowHeight).padding(horizontal = s.SliderInset)) {
        Row(Modifier.fillMaxWidth().height(s.SliderLabelCentre * 2), verticalAlignment = Alignment.CenterVertically) {
            Text(name, Modifier.weight(1f), color = k.name, fontSize = 15.sp, maxLines = 1)
            Text(text, color = k.value, fontSize = 15.sp, maxLines = 1)
        }
        BoxWithConstraints(
            Modifier.fillMaxWidth().offset(y = s.SliderTrackCentre - 12.dp).height(24.dp)
                .pointerInput(Unit) { detectTapGestures { p -> change((p.x / size.width).coerceIn(0f, 1f)) } }
                .pointerInput(Unit) { detectHorizontalDragGestures { ch, _ -> change((ch.position.x / size.width).coerceIn(0f, 1f)) } },
            contentAlignment = Alignment.CenterStart,
        ) {
            val w = maxWidth
            Box(Modifier.fillMaxWidth().height(3.dp).clip(CircleShape).background(k.sliderTrack))
            Box(Modifier.width(w * v).height(3.dp).clip(CircleShape).background(c.accent))
            Box(Modifier.offset(x = (w - 16.dp) * v).size(16.dp).clip(CircleShape).background(c.accent).border(1.dp, c.onAccent, CircleShape))
        }
    }
}

/**
 * A rim's colour round a disc, clockwise from 3 o'clock as a sweep runs: [axis] on the four axes,
 * [bright] at the lower right and upper left (a light from the upper left), [dim] at the lower left
 * and upper right, blended between.
 */
fun diagonalRimStops(axis: Color, bright: Color, dim: Color): List<Pair<Float, Color>> =
    listOf(0f to axis, 0.125f to bright, 0.25f to axis, 0.375f to dim, 0.5f to axis, 0.625f to bright, 0.75f to axis, 0.875f to dim, 1f to axis)

/** [diagonalRimStops] as a brush round the disc's middle. */
fun diagonalRim(axis: Color, bright: Color, dim: Color): Brush = Brush.sweepGradient(*diagonalRimStops(axis, bright, dim).toTypedArray())
