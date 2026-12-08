package io.github.artcraftandroid.procraftpocket

import android.app.Application
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.github.artcraftandroid.procraft.core.ArtworkStore
import io.github.artcraftandroid.procraft.core.CanvasPreset
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.ThumbnailImage
import io.github.artcraftandroid.procraft.core.ToolKind
import io.github.artcraftandroid.procraft.core.presetHeight
import io.github.artcraftandroid.procraft.core.presetWidth
import java.io.File
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

/** The eyedropper's ring at window pixel ([x], [y]), with the colour under it (0xRRGGBB) once read. */
data class PickRing(val x: Float, val y: Float, val rgb: Int?)

/** What is open over the canvas: one panel at a time, as on the phone. */
enum class Panel { Brushes, Studio, Layers, Colours, Adjustments, Selection, Transform, Actions }

/**
 * Pocket's state: the gallery of the artworks in the app's own folder, the artwork open on the
 * canvas (which outlives configuration changes), and what the interface shows over it. What the
 * canvas does is the core's: this only forwards and reads it back.
 */
class PocketViewModel(app: Application) : AndroidViewModel(app) {
    private val store = ArtworkStore.open(File(app.filesDir, "artworks").path)
    private val prefs = PocketPrefs(app)

    /** Where the brush libraries are kept. */
    private val brushesDir = File(app.filesDir, "brushes").path

    var screen by mutableStateOf<PocketScreen>(PocketScreen.Gallery)
        private set

    var items by mutableStateOf<List<GalleryItem>>(emptyList())
        private set

    /** The open artwork's session, while [screen] is the canvas. */
    var session by mutableStateOf<CanvasSession?>(null)
        private set

    /** Opening or making an artwork: further taps wait. */
    var busy by mutableStateOf(false)
        private set

    /** The light interface (Actions › Prefs); off, the interface is dark. */
    var lightInterface by mutableStateOf(prefs.lightInterface)
        private set

    /** The side bar's lower slider shows (Actions › Prefs). */
    var pressureSlider by mutableStateOf(prefs.pressureSlider)
        private set

    var rightHanded by mutableStateOf(prefs.rightHanded)
        private set

    /** The panel open over the canvas, if any. */
    var panel by mutableStateOf<Panel?>(null)
        private set

    /** The tool cluster shows both rows. */
    var clusterExpanded by mutableStateOf(false)

    /** The message bar's words (a bold verb, then what it did), while it shows. */
    var message by mutableStateOf<Pair<String, String>?>(null)
        private set

    /** Bumped whenever the canvas changes in a way the interface reads back (tool, brush, layers, colour). */
    var revision by mutableIntStateOf(0)
        private set

    /** The secondary colour (0xRRGGBB), the swatch beside the colour in use. */
    var secondary by mutableIntStateOf(0xFFFFFF)

    /** The new-canvas sheet is open over the gallery. */
    var newCanvasOpen by mutableStateOf(false)

    private var messageJob: Job? = null

    /** Completed once the canvas's view has let the open session's window go. */
    private var released = CompletableDeferred<Unit>()

    init {
        refresh()
    }

    fun refresh() {
        viewModelScope.launch {
            items = withContext(Dispatchers.IO) { galleryItems(store.list(null)) }
        }
    }

    fun changeLightInterface(on: Boolean) {
        lightInterface = on
        prefs.lightInterface = on
        session?.setLightInterface(on)
    }

    fun changePressureSlider(on: Boolean) {
        pressureSlider = on
        prefs.pressureSlider = on
    }

    fun changeRightHanded(on: Boolean) {
        rightHanded = on
        prefs.rightHanded = on
    }

    /** Opens [p], or closes it when it is open: one panel at a time. */
    fun toggle(p: Panel) = open(if (panel == p) null else p)

    fun open(p: Panel?) {
        panel = p
        // what opens over a panel goes with it
        delaysOpen = false
        brushScalingOpen = false
    }

    /** The canvas changed: what the interface reads from it is read again. */
    fun changed() {
        revision++
    }

    /** The tool the canvas paints with, as the core keeps it. */
    fun tool(): ToolKind = session?.info()?.tool ?: ToolKind.PAINT

    /** A tool's button: the tool chosen, or the brush library when it already was. */
    fun tapTool(t: ToolKind) {
        val s = session ?: return
        if (s.info().tool == t && panel == null) {
            panel = Panel.Brushes
        } else {
            s.setTool(t)
            panel = null
        }
        changed()
    }

    /** The side bar's sliders as the core holds them for the tool's brush: size, then opacity. */
    fun sliders(): Pair<Float, Float> = session?.info()?.let { it.size to it.opacity } ?: (0.3f to 1f)

    fun setSize(v: Float) {
        session?.setBrushSize(v)
        changed()
    }

    fun setOpacity(v: Float) {
        session?.setBrushOpacity(v)
        changed()
    }

    /** Every stroke's smoothing, as Actions › Prefs sets it. */
    var stabilisation by mutableFloatStateOf(prefs.stabilisation)
        private set
    var motionFiltering by mutableFloatStateOf(prefs.motionFiltering)
        private set
    var motionExpression by mutableFloatStateOf(prefs.motionExpression)
        private set
    var tipAttached by mutableStateOf(prefs.tipAttached)
        private set

    /** Changes the strokes' smoothing, kept for next time and handed to the canvas. */
    fun changeInput(stabilisation: Float = this.stabilisation, motion: Float = motionFiltering, expression: Float = motionExpression, tip: Boolean = tipAttached) {
        this.stabilisation = stabilisation.coerceIn(0f, 1f)
        motionFiltering = motion.coerceIn(0f, 1f)
        motionExpression = expression.coerceIn(0f, 1f)
        tipAttached = tip
        prefs.stabilisation = this.stabilisation
        prefs.motionFiltering = motionFiltering
        prefs.motionExpression = motionExpression
        prefs.tipAttached = tip
        session?.let { applyInput(it) }
    }

    private fun applyInput(s: CanvasSession) = s.setInputSettings(stabilisation, motionFiltering, motionExpression, 0f, tipAttached, emptyList())

    /** Delays & Timers as set, its sheet open, Brush scaling and its menu open. */
    var delays by mutableStateOf(prefs.delays)
        private set
    var delaysOpen by mutableStateOf(false)
    var brushOnScreen by mutableStateOf(prefs.brushOnScreen)
        private set
    var brushScalingOpen by mutableStateOf(false)

    fun changeDelay(row: DelayRow, value: Float) {
        delays = delays.with(row, value)
        prefs.delays = delays
        session?.let { applyTouches(it) }
    }

    fun changeBrushScaling(onScreen: Boolean) {
        brushOnScreen = onScreen
        prefs.brushOnScreen = onScreen
        session?.setBrushScaling(onScreen)
    }

    private fun applyTouches(s: CanvasSession) {
        s.setTouchSettings(pocketTouchSettings(delays))
        s.setSelectionVisibility(delays.maskVisibility)
    }

    /** The Copy & Paste panel (three fingers swiped down) is open. */
    var copyPasteOpen by mutableStateOf(false)

    /** What was cut or copied, to paste; none yet. */
    var clipboard by mutableStateOf<ThumbnailImage?>(null)
        private set

    /** The eyedropper under a held finger: where, and the colour under it once read. */
    var picking by mutableStateOf<PickRing?>(null)
        private set

    private var pickJob: Job? = null
    private var pendingPick: Pair<Float, Float>? = null

    /** Cut: the current layer's content (within the selection) to the clipboard, cleared from the layer. */
    fun cut() = clip { it.cutLayer() }

    /** Copy: the current layer's content (within the selection) to the clipboard. */
    fun copy() = clip { it.copyLayer() }

    /** Copy All: the whole canvas as it shows, to the clipboard. */
    fun copyAll() = clip { it.copyCanvas() }

    /** Paste: the clipboard on a new layer. */
    fun paste() {
        val s = session ?: return
        val image = clipboard ?: return
        s.paste(image)
        closeCopyPaste()
    }

    /** Duplicate: the selection on a layer of its own, or without one the current layer copied. */
    fun duplicate() {
        val s = session ?: return
        if (s.hasSelection()) s.copySelectionToLayer() else s.layers().firstOrNull { it.current }?.let { s.duplicateLayer(it.id) }
        closeCopyPaste()
    }

    /** Cut & Paste: the selection moved onto a layer of its own. */
    fun cutAndPaste() {
        val s = session ?: return
        val cut = s.cutLayer() ?: return closeCopyPaste()
        s.pasteFromSelection(cut)
        closeCopyPaste()
    }

    private fun clip(take: (CanvasSession) -> ThumbnailImage?) {
        val s = session ?: return
        take(s)?.let { clipboard = it }
        closeCopyPaste()
    }

    private fun closeCopyPaste() {
        copyPasteOpen = false
        panel = null
        changed()
    }

    /**
     * The held finger's eyedropper moved to window pixel ([x], [y]): the colour under it is read
     * off the main thread, the newest point replacing any not read yet.
     */
    fun pickAt(x: Float, y: Float) {
        pendingPick = x to y
        picking = PickRing(x, y, picking?.rgb)
        if (pickJob?.isActive == true) return
        pickJob = viewModelScope.launch {
            while (true) {
                val (px, py) = pendingPick ?: break
                pendingPick = null
                val s = session ?: break
                val rgb = withContext(Dispatchers.Default) { runCatching { s.pick(px, py, 1u)?.rgb?.toInt() }.getOrNull() }
                val now = picking ?: break
                picking = PickRing(px, py, rgb ?: now.rgb)
            }
        }
    }

    /** The finger let go: the colour under it becomes the one in use (once read, for a quick lift). */
    fun finishPick() {
        val job = pickJob
        viewModelScope.launch {
            job?.join()
            picking?.rgb?.let { rgb -> session?.setColor(((rgb shr 16) and 0xFF) / 255f, ((rgb shr 8) and 0xFF) / 255f, (rgb and 0xFF) / 255f) }
            picking = null
            pendingPick = null
            changed()
        }
    }

    fun cancelPick() {
        pendingPick = null
        picking = null
    }

    fun undo() = step(session?.undo(), "Undo")

    fun redo() = step(session?.redo(), "Redo")

    /** An undo or redo the touches or a button did: its message, as the phone shows it. */
    fun step(name: String?, verb: String) {
        changed()
        if (name == null) return
        message = verb to name
        messageJob?.cancel()
        messageJob = viewModelScope.launch {
            delay(MESSAGE_MS)
            message = null
        }
    }

    /** Makes a new artwork the size of a [screenWidth] × [screenHeight] pixel screen and opens it. */
    fun newCanvas(screenWidth: Int, screenHeight: Int) = start {
        val (w, h) = screenCanvas(screenWidth, screenHeight)
        val dir = store.newFolder(null)
        CanvasSession(w.toUInt(), h.toUInt()) to dir
    }

    /** Makes a new artwork as [preset] says (size, resolution, colour profile) and opens it. */
    fun newCanvas(preset: CanvasPreset) = start {
        val dir = store.newFolder(null)
        val s = CanvasSession(presetWidth(preset), presetHeight(preset))
        s.setNewProfile(preset.profile)
        s.setDpi(preset.dpi)
        s to dir
    }

    fun open(item: GalleryItem) = start {
        CanvasSession.open(item.dir) to item.dir
    }

    /** The gallery's artworks [dirs] go (after the delete dialog), or are duplicated, or stacked together. */
    fun deleteArtworks(dirs: Collection<String>) = gallery { dirs.forEach { store.delete(it) } }

    fun duplicateArtworks(dirs: Collection<String>) = gallery { dirs.forEach { store.duplicate(it) } }

    fun stackArtworks(dirs: Collection<String>) = gallery { if (dirs.size > 1) store.stack(dirs.toList()) }

    private fun gallery(change: () -> Unit) {
        viewModelScope.launch {
            items = withContext(Dispatchers.IO) {
                runCatching(change).onFailure { Log.e(TAG, "changing the gallery", it) }
                galleryItems(store.list(null))
            }
        }
    }

    private fun start(make: () -> Pair<CanvasSession, String>) {
        if (busy || session != null) return
        busy = true
        newCanvasOpen = false
        viewModelScope.launch {
            val made = withContext(Dispatchers.IO) {
                runCatching { make().also { it.first.openBrushes(brushesDir) } }.onFailure { Log.e(TAG, "opening an artwork", it) }.getOrNull()
            }
            busy = false
            if (made == null) return@launch
            released = CompletableDeferred()
            made.first.setLightInterface(lightInterface)
            applyInput(made.first)
            applyTouches(made.first)
            made.first.setBrushScaling(brushOnScreen)
            session = made.first
            panel = null
            screen = PocketScreen.Canvas(made.second)
            changed()
        }
    }

    /** Back: an open panel closes; else the canvas saves and goes back to the gallery. False on the gallery (the app goes). */
    fun back(): Boolean {
        // what is open over the canvas closes first, the newest first
        if (copyPasteOpen || delaysOpen || brushScalingOpen || panel != null) {
            if (copyPasteOpen) copyPasteOpen = false else if (delaysOpen) delaysOpen = false else if (brushScalingOpen) brushScalingOpen = false else open(null)
            return true
        }
        val canvas = screen as? PocketScreen.Canvas ?: return false
        val s = session
        val waitFor = released
        screen = backFrom(canvas) ?: PocketScreen.Gallery
        session = null
        clusterExpanded = false
        if (s != null) {
            viewModelScope.launch {
                withContext(Dispatchers.IO) {
                    runCatching { s.save(canvas.dir) }.onFailure { Log.e(TAG, "saving the artwork", it) }
                    runCatching { s.keepBrushes(brushesDir) }.onFailure { Log.e(TAG, "keeping the brushes", it) }
                }
                // the session goes once its window has (the canvas view leaves with the screen)
                withTimeoutOrNull(RELEASE_WAIT_MS) { waitFor.await() }
                s.close()
                refresh()
            }
        }
        return true
    }

    /** The canvas's view let the session's window go. */
    fun canvasReleased() {
        released.complete(Unit)
    }

    override fun onCleared() {
        val s = session ?: return
        val dir = (screen as? PocketScreen.Canvas)?.dir ?: return
        runCatching { s.save(dir) }.onFailure { Log.e(TAG, "saving the artwork", it) }
    }

    private companion object {
        const val TAG = "ProCraftPocket"
        const val RELEASE_WAIT_MS = 5_000L
        const val MESSAGE_MS = 1_500L
    }
}
