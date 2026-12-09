package io.github.artcraftandroid.procraftpocket

import android.app.Application
import android.os.SystemClock
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.ImageBitmap
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import io.github.artcraftandroid.procraft.core.AnimationSettings
import io.github.artcraftandroid.procraft.core.ArtworkStore
import io.github.artcraftandroid.procraft.core.animationNextDue
import io.github.artcraftandroid.procraft.core.animationNextStep
import io.github.artcraftandroid.procraft.core.CanvasPreset
import io.github.artcraftandroid.procraft.core.BarsStep
import io.github.artcraftandroid.procraft.core.CanvasSession
import io.github.artcraftandroid.procraft.core.Gradients
import io.github.artcraftandroid.procraft.core.CropShown
import io.github.artcraftandroid.procraft.core.GuideInfo
import io.github.artcraftandroid.procraft.core.GuideType
import io.github.artcraftandroid.procraft.core.ThumbnailImage
import io.github.artcraftandroid.procraft.core.ToolKind
import io.github.artcraftandroid.procraft.core.TransformBox
import io.github.artcraftandroid.procraft.core.TransformHandle
import io.github.artcraftandroid.procraft.core.TransformKind
import io.github.artcraftandroid.procraft.core.addSystemTextFonts
import io.github.artcraftandroid.procraft.core.autoBarsStep
import io.github.artcraftandroid.procraft.core.convertColor
import io.github.artcraftandroid.procraft.core.presetHeight
import io.github.artcraftandroid.procraft.core.presetWidth
import io.github.artcraftandroid.procraft.core.textStyleFaces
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

    /** Bumped after every touch on the canvas: what sits on it in window pixels (the pucks) is placed again. */
    var viewTick by mutableIntStateOf(0)
        private set

    /** The secondary colour (0xRRGGBB), the swatch beside the colour in use. */
    var secondary by mutableIntStateOf(0xFFFFFF)

    /** The new-canvas sheet is open over the gallery. */
    var newCanvasOpen by mutableStateOf(false)

    /** Canvas presets made in the custom canvas editor (after the standard ones), and the editor open. */
    private val presetStore = PresetStore(app)
    var userPresets by mutableStateOf(presetStore.presets())
        private set
    var customCanvasOpen by mutableStateOf(false)
        private set

    /** The new-canvas sheet's +: the custom canvas editor. */
    fun openCustomCanvas() {
        customCanvasOpen = true
    }

    /** The editor's Cancel: back to the gallery, the new-canvas sheet closed too. */
    fun closeCustomCanvas() {
        customCanvasOpen = false
        newCanvasOpen = false
    }

    /** What the editor opens with: the last canvas made in it. */
    fun customCanvasStart(): CanvasPreset = presetStore.start()

    /** The editor's Done: [p] kept as a preset at the end of the list, and made into an artwork (its background, profile and time-lapse settings too). */
    fun finishCustomCanvas(p: CanvasPreset) {
        closeCustomCanvas()
        userPresets = userPresets + p
        presetStore.keep(userPresets, p)
        val bg = p.background.toInt()
        val rgb = listOf(((bg shr 16) and 255) / 255f, ((bg shr 8) and 255) / 255f, (bg and 255) / 255f)
        start(then = { timeLapse.setSettings(io.github.artcraftandroid.procraft.core.TimeLapseSettings(p.timeLapseResolution, p.timeLapseQuality, p.timeLapseHevc)) }) {
            val dir = store.newFolder(null)
            val s = CanvasSession.newCustom(presetWidth(p).coerceAtLeast(1u), presetHeight(p).coerceAtLeast(1u), p.dpi, rgb, !p.backgroundHidden, "Untitled Artwork")
            s.setNewProfile(p.profile)
            s to dir
        }
    }

    private var messageJob: Job? = null

    /** The artwork's Reference window (Actions › Canvas › Reference). */
    val reference = PocketReference(viewModelScope, app)

    /** The artwork's time-lapse, and its replay open over everything (Actions › Video). */
    val timeLapse = PocketTimeLapse(viewModelScope)
    var replaying by mutableStateOf(false)

    /** The palettes, kept by the shared core (Colours › Palettes). */
    val palettes = PocketPaletteStore(viewModelScope, app) { bold, rest -> say(bold, rest) }

    /** The gradients Gradient Map maps by, kept as the tablet keeps them. */
    val gradients: Gradients = Gradients.open(File(app.filesDir, "gradients.json").path)

    /** The menu open over everything, if any, and the alert asking before something goes. */
    var menu by mutableStateOf<MenuShown?>(null)
    var alert by mutableStateOf<AlertShown?>(null)

    /** Makes 0xRRGGBB the colour painted with. */
    fun useColour(rgb: Int) {
        val s = session ?: return
        s.setColor(((rgb shr 16) and 0xFF) / 255f, ((rgb shr 8) and 0xFF) / 255f, (rgb and 0xFF) / 255f)
        changed()
    }

    /** Completed once the canvas's view has let the open session's window go. */
    private var released = CompletableDeferred<Unit>()

    init {
        // where imported colour profiles are kept
        io.github.artcraftandroid.procraft.core.setProfileFolder(File(app.filesDir, "icc").path)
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
        menu = null
        alert = null
        delaysOpen = false
        brushScalingOpen = false
    }

    /** The canvas changed: what the interface reads from it is read again. */
    fun changed() {
        revision++
        // drawing assist is the current layer's
        session?.let { s ->
            if (guideEditing || guide?.on == true) guide = s.guide()
            readAnimation(s)
        }
        // the canvas as it now is, for the Reference window and the time-lapse
        reference.refresh()
        timeLapse.record { say("Time-lapse", it) }
    }

    /** Time-lapse Replay opens over everything. */
    fun openReplay() {
        open(null)
        replaying = true
    }

    /** Actions › Video › Time-lapse Recording. */
    fun setTimeLapseRecording(on: Boolean) = timeLapse.changeRecording(on)

    /** What Canvas information's Video page reads of the time-lapse. */
    fun lapseFacts(): LapseFacts? = timeLapse.facts()

    /** Animation Assist (or Page Assist: [AnimationSettings.pages]) as the core keeps it; null while both are off. */
    var animation by mutableStateOf<AnimationSettings?>(null)
        private set

    /** The frames' layers; each place along the strip, its frame; the current frame; the place playing. */
    var animationFrameIds by mutableStateOf<List<ULong>>(emptyList())
        private set
    var animationPlaces by mutableStateOf<List<Int>>(emptyList())
        private set
    var currentFrame by mutableStateOf<Int?>(null)
        private set
    var playingPlace by mutableStateOf<Int?>(null)
        private set

    /** Animation Assist's Settings, or the current frame's options, open over its bar. */
    var animationSettingsOpen by mutableStateOf(false)
    var frameOptionsOpen by mutableStateOf(false)

    /** The frames' pictures on the strip, by layer. */
    val frameThumbs = mutableStateMapOf<ULong, ImageBitmap>()

    private var thumbJob: Job? = null
    private var playJob: Job? = null
    private val playLock = Any()
    private var playRound = 0

    /** Actions › Canvas › Animation Assist and Page Assist (one at a time: the core turns the other off). */
    fun setAnimationAssist(on: Boolean) {
        stopPlaying()
        session?.setAnimationAssist(on)
        changed()
    }

    fun setPageAssist(on: Boolean) {
        stopPlaying()
        session?.setPageAssist(on)
        changed()
    }

    private fun readAnimation(s: CanvasSession) {
        val a = s.animationSettings()
        animation = a
        if (a == null) {
            if (animationFrameIds.isNotEmpty() || playingPlace != null) {
                stopPlaying()
                animationFrameIds = emptyList()
                animationPlaces = emptyList()
                currentFrame = null
                frameThumbs.clear()
            }
            animationSettingsOpen = false
            frameOptionsOpen = false
            return
        }
        val ids = s.animationFrames()
        animationFrameIds = ids
        animationPlaces = s.animationSequence().map { it.toInt() }
        currentFrame = s.currentFrame()?.toInt()
        // the pictures read again a moment after the last change, off the main thread
        thumbJob?.cancel()
        thumbJob = viewModelScope.launch {
            delay(THUMBS_AFTER_MS)
            for (id in ids) {
                val t = withContext(Dispatchers.Default) { runCatching { s.frameThumbnail(id, FRAME_THUMB_SIDE) }.getOrNull()?.toImageBitmap() }
                if (session !== s) return@launch
                if (t != null) frameThumbs[id] = t
            }
        }
    }

    /** A place on the strip tapped: its frame becomes the current one; the current one's options open (Animation Assist). */
    fun tapPlace(place: Int) {
        stopPlaying()
        val frame = animationPlaces.getOrNull(place) ?: return
        if (frame == currentFrame && animation?.pages == false) {
            frameOptionsOpen = !frameOptionsOpen
            animationSettingsOpen = false
            return
        }
        frameOptionsOpen = false
        animationFrameIds.getOrNull(frame)?.let { session?.selectLayer(it) }
        changed()
    }

    /** Add Frame (New Page): a frame after the current one. */
    fun addFrame() {
        stopPlaying()
        frameOptionsOpen = false
        session?.addFrame()
        changed()
    }

    private fun currentFrameId(): ULong? = currentFrame?.let { animationFrameIds.getOrNull(it) }

    fun duplicateFrame() {
        frameOptionsOpen = false
        currentFrameId()?.let { session?.duplicateLayer(it) }
        changed()
    }

    fun deleteFrame() {
        frameOptionsOpen = false
        currentFrameId()?.let { session?.deleteLayer(it) }
        changed()
    }

    /** Bumped as the hold changes, so its sheet reads it again. */
    var holdVersion by mutableIntStateOf(0)
        private set

    fun frameHold(): Int {
        holdVersion
        return currentFrameId()?.let { session?.frameHold(it)?.toInt() } ?: 0
    }

    /** The hold dragged to [frames]; [endFrameHold] makes the drag one undo step. */
    fun changeFrameHold(frames: Int) {
        val s = session ?: return
        val id = currentFrameId() ?: return
        s.changeFrameHold(id, frames.coerceIn(0, MAX_HOLD).toUInt(), false)
        animationPlaces = s.animationSequence().map { it.toInt() }
        holdVersion++
    }

    fun endFrameHold() {
        val s = session ?: return
        val id = currentFrameId() ?: return
        s.changeFrameHold(id, frameHold().toUInt(), true)
        changed()
    }

    /** A change on the Settings sheet (or the frame's options). */
    fun changeAnimation(f: (AnimationSettings) -> AnimationSettings) {
        val s = session ?: return
        val a = animation ?: return
        s.setAnimationSettings(f(a))
        animation = s.animationSettings()
    }

    fun togglePlaying() = if (playingPlace != null) stopPlaying() else play()

    /** Plays the frames in order, each on the beat at the frames per second set, as the playback says. */
    private fun play() {
        val s = session ?: return
        val a = animation ?: return
        val places = s.animationSequence().map { it.toInt() }
        val order = s.animationPlayedPlaces().map { it.toInt() }.filter { it in places.indices }
        if (order.isEmpty()) return
        animationSettingsOpen = false
        frameOptionsOpen = false
        playJob?.cancel()
        val played = synchronized(playLock) { ++playRound }
        playJob = viewModelScope.launch {
            var at = 0
            var step = 1
            var due = SystemClock.uptimeMillis().toDouble()
            while (true) {
                val place = order[at]
                playingPlace = place
                val frame = places[place]
                withContext(Dispatchers.Default) {
                    synchronized(playLock) { if (playRound == played) s.setPlayFrame(frame.toUInt()) }
                }
                val fps = (animation?.fps ?: a.fps).coerceAtLeast(1u)
                due = animationNextDue(due, SystemClock.uptimeMillis().toDouble(), fps)
                delay((due - SystemClock.uptimeMillis()).toLong().coerceAtLeast(0L))
                val next = animationNextStep(a.playback, order.size.toUInt(), at.toUInt(), step) ?: break
                at = next.at.toInt()
                step = next.step
            }
        }
    }

    fun stopPlaying() {
        playJob?.cancel()
        playJob = null
        if (playingPlace != null) {
            playingPlace = null
            synchronized(playLock) {
                playRound++
                session?.setPlayFrame(null)
            }
        }
    }

    /** The drawing guide as the core shows it (its lines and handles in window pixels). */
    var guide by mutableStateOf<GuideInfo?>(null)
        private set

    /** The Drawing Guide editor is open; its card pulled up; Type of Symmetry over it. */
    var guideEditing by mutableStateOf(false)
        private set
    var guideTall by mutableStateOf(false)
    var symmetryTypeOpen by mutableStateOf(false)

    /** Actions › Canvas › Drawing Guide. */
    fun setGuideOn(on: Boolean) {
        val s = session ?: return
        guide = s.setGuideOn(on)
        changed()
    }

    /** Edit Drawing Guide: the guide on, the canvas moving into the middle, the touches working its handles. */
    fun openGuideEditor() {
        val s = session ?: return
        open(null)
        if (!s.guide().on) s.setGuideOn(true)
        guide = s.guideEditBegin()
        s.setTouchGuideEditing(true)
        guideEditing = true
        guideTall = false
        symmetryTypeOpen = false
        followView()
    }

    /** The editor closes: Done keeps the changes, Cancel drops them (the guide stays on). */
    fun closeGuideEditor(keep: Boolean) {
        val s = session ?: return
        if (!guideEditing) return
        s.setTouchGuideEditing(false)
        guide = s.guideEditEnd(keep)
        guideEditing = false
        guideTall = false
        symmetryTypeOpen = false
        followView()
        changed()
    }

    fun chooseGuideKind(kind: GuideType) = changeGuide { it.setGuideKind(kind) }

    /** A change on the editor's card: the guide as it now is. */
    fun changeGuide(change: (CanvasSession) -> GuideInfo) {
        val s = session ?: return
        guide = change(s)
    }

    /** The guide's handles were dragged on the canvas, or a tap gave it a point. */
    fun guideTouched() {
        session?.let { guide = it.guide() }
    }

    /** The view moved (a gesture, the window): what is drawn over the canvas follows it. */
    fun refreshView() {
        val s = session ?: return
        if (guideEditing || guide?.on == true) guide = s.guide()
        if (crop != null) readCrop()
        if (transformBox != null) transformView = s.viewMatrix()
    }

    private var settling: Job? = null

    /** What is drawn over the canvas follows the view each frame while it moves into place. */
    fun followView() {
        val s = session ?: return
        settling?.cancel()
        settling = viewModelScope.launch {
            val until = System.nanoTime() + (s.viewSettleSeconds() * 1e9).toLong() + SETTLE_MARGIN_NS
            while (System.nanoTime() < until && s.viewMoving()) {
                refreshView()
                delay(FRAME_MS)
            }
            refreshView()
        }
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

    /** Canvas information (Actions › Canvas) is open over everything. */
    var canvasInfoOpen by mutableStateOf(false)

    fun openCanvasInfo() {
        open(null)
        canvasInfoOpen = true
    }

    /**
     * Canvas information's Done: the artwork's [name] (unless blank) and [author]; the author's
     * [photo] (a picture's bytes, if one was picked) and [signature] (strokes of x, y across its
     * box) kept in the artwork's folder off the main thread; and the colour profile [profile], if
     * another was picked (the colour in use turned into it).
     */
    fun keepCanvasInfo(name: String, author: String, photo: ByteArray?, signature: List<List<Float>>, profile: String?) {
        val s = session ?: return
        if (name.isNotBlank() && name.trim() != s.name()) s.setName(name.trim())
        s.setAuthor(author)
        if (profile != null) {
            val from = s.profile()
            val rgb = s.color().let { c -> c.take(3).fold(0) { acc, v -> (acc shl 8) or (v.coerceIn(0f, 1f) * 255f + 0.5f).toInt() } }
            if (s.changeProfile(profile)) {
                val to = convertColor(rgb.toUInt(), from, profile).toInt()
                s.setColor(((to shr 16) and 0xFF) / 255f, ((to shr 8) and 0xFF) / 255f, (to and 0xFF) / 255f)
            }
        }
        val dir = (screen as? PocketScreen.Canvas)?.dir
        if (dir != null) {
            viewModelScope.launch(Dispatchers.IO) {
                if (photo != null) runCatching { io.github.artcraftandroid.procraft.core.writePhoto(dir, photo) }.onFailure { Log.e(TAG, "keeping the photo", it) }
                runCatching { io.github.artcraftandroid.procraft.core.writeSignature(dir, signature) }.onFailure { Log.e(TAG, "keeping the signature", it) }
            }
        }
        changed()
    }

    /** The cluster and the side bar have stepped aside while painting (Auto-hide Interface). */
    var barsHidden by mutableStateOf(false)
        private set

    /** Where the cluster and the side bar stand now, window pixels: what may step aside. */
    var barEdges: List<Edges> = emptyList()

    private var lastLaid = 0L
    private var barsBack: Job? = null

    /**
     * After each touch: Auto-hide Interface (while a stroke is laid the cluster and the side bar
     * step aside if they cover any of the canvas, and come back once none has been laid for its
     * delay in Delays & Timers; the shared core decides), and Crop & Resize's frame read again.
     */
    fun followTouch() {
        val s = session ?: return
        viewTick++
        if (crop != null) readCrop()
        val painting = s.layingStroke()
        val now = System.nanoTime()
        if (painting) lastLaid = now
        val wait = delays.autoHide.toDouble()
        val cover = painting && !barsHidden && s.info().let { i -> barsCover(canvasEdges(s.viewMatrix(), i.width.toInt(), i.height.toInt()), barEdges) }
        when (autoBarsStep(true, painting, !barsHidden, barsHidden, cover, (now - lastLaid) / 1e9, wait)) {
            BarsStep.HIDE -> barsHidden = true
            BarsStep.SHOW -> barsHidden = false
            BarsStep.STAY -> Unit
        }
        // let go: looked at again once the delay has gone
        barsBack?.cancel()
        if (barsHidden && !painting) {
            barsBack = viewModelScope.launch {
                delay((wait * 1000).toLong().coerceAtLeast(0L) + 1L)
                followTouch()
            }
        }
    }

    /** Crop & Resize, while it is open, as the core shows it; its card pulled up. */
    var crop by mutableStateOf<CropShown?>(null)
        private set
    var cropTall by mutableStateOf(false)

    /** Crop & Resize starts: the canvas fitted and shrunk, the whole of it in the frame, the touches working the frame. */
    fun beginCrop() {
        val s = session ?: return
        open(null)
        s.cropBegin()
        s.setTouchCropping(true)
        cropTall = false
        readCrop()
        followView()
    }

    fun readCrop() {
        crop = session?.cropShown()
    }

    /** A change on Crop & Resize's card, then the crop read again. */
    fun changeCrop(change: (CanvasSession) -> Unit) {
        session?.let(change)
        readCrop()
    }

    /** Crop & Resize ends: Done crops (and resizes) the canvas, Cancel leaves it; either way it is fitted again. */
    fun endCrop(keep: Boolean) {
        val s = session ?: return
        if (crop == null) return
        crop = null
        cropTall = false
        s.setTouchCropping(false)
        s.cropEnd(keep)
        followView()
        changed()
    }

    /**
     * Transform, while its sheet is open: the box as the core last gave it, the view it is drawn
     * through (`[a, b, c, d, e, f]`, window pixels) and the kind chosen; the node a touch holds and
     * where, and the rotate or box-turning node let go away from its place (it springs back).
     */
    var transformBox by mutableStateOf<TransformBox?>(null)
        private set
    var transformView by mutableStateOf<List<Float>>(emptyList())
        private set
    var transformKind by mutableStateOf(TransformKind.FREEFORM)
        private set
    var transformHeld by mutableStateOf<Pair<TransformHandle, Offset>?>(null)
        private set
    var transformLetGo by mutableStateOf<Pair<TransformHandle, Offset>?>(null)

    /** The box the core gave after a change (begun, a kind chosen, a button, a drag); none keeps the one shown. Only while Transform is open. */
    fun showTransform(box: TransformBox?, kind: TransformKind = transformKind) {
        val s = session ?: return
        if (panel != Panel.Transform) return
        transformKind = kind
        if (box != null) transformBox = box
        transformView = s.viewMatrix()
    }

    /** A transform's touch holds [handle] at window pixel ([x], [y]); none: nothing held (the pointer went). */
    fun holdTransform(handle: TransformHandle?, x: Float, y: Float) {
        if (transformBox == null) return
        transformHeld = handle?.let { it to Offset(x, y) }
    }

    /** A transform's touch let go of [handle] at window pixel ([x], [y]): a rotate or box-turning node springs back from there. */
    fun letGoTransform(handle: TransformHandle, x: Float, y: Float) {
        transformHeld = null
        if (transformBox != null && (handle == TransformHandle.Rotate || handle == TransformHandle.TurnBox)) transformLetGo = handle to Offset(x, y)
    }

    /** Transform's sheet closed: the box goes. */
    fun clearTransform() {
        transformBox = null
        transformHeld = null
        transformLetGo = null
    }

    /**
     * Actions › Add › Insert a file, Insert a photo, Take a photo: the picture at [uri] on a new
     * layer above the current one, fitted to the canvas, then Transform open on it; a moving GIF's
     * frames go on the timeline instead. Told on the message bar when it can't be.
     */
    fun insertPicture(uri: android.net.Uri) {
        val s = session ?: return
        val context: Application = getApplication()
        open(null)
        viewModelScope.launch {
            val type = withContext(Dispatchers.IO) { runCatching { context.contentResolver.getType(uri) }.getOrNull() }
            val name = withContext(Dispatchers.IO) { providedName(context, uri) }
            if (isGif(type, name)) {
                val bytes = withContext(Dispatchers.IO) { runCatching { context.contentResolver.openInputStream(uri)?.use { it.readBytes() } }.getOrNull() }
                // a still GIF is none: it comes in as a picture
                val frames = bytes?.takeIf { session === s }?.let { withContext(Dispatchers.Default) { runCatching { s.insertGifFrames(it, false) }.getOrNull() } }
                if (frames != null) {
                    changed()
                    if (frames.added == 0u) say("Insert", if (frames.full) "no room for more layers" else "this picture can't be opened")
                    else say("Frames", "saved to timeline")
                    return@launch
                }
            }
            val image = withContext(Dispatchers.IO) { readPicture(context, uri, premultiplied = false, most = INSERT_MOST_SIDE) }
            if (session !== s) return@launch
            when {
                image == null -> say("Insert", "this picture can't be opened")
                s.insertImage(image, false) == null -> say("Insert", "no room for more layers")
                else -> {
                    changed()
                    open(Panel.Transform)
                }
            }
        }
    }

    /**
     * Actions › Add › Add text: "Text" on a new text layer above the current one, in a medium sans
     * in the colour in use, sized and placed as new text is (the core lays it out once it has the
     * phone's fonts).
     */
    fun addText() {
        val s = session ?: return
        open(null)
        val window = getApplication<Application>().resources.displayMetrics
        viewModelScope.launch {
            val style = withContext(Dispatchers.IO) {
                addTextFontsOnce()
                mediumStyle(textStyleFaces().map { Triple(it.name, it.weight.toInt(), it.italic) })
            }
            if (session !== s) return@launch
            val info = s.newTextPlaced(newTextInfo(s.color(), style), window.widthPixels.toFloat(), window.heightPixels.toFloat(), window.density)
            if (s.textBegin(null, info) == null) {
                say("Add text", "no room for more layers")
                return@launch
            }
            withContext(Dispatchers.Default) { s.drawTextIntoLayer() }
            s.textEnd(true)
            changed()
        }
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

    /** The eyedropper over the Reference window's picture at window pixel ([x], [y]): the colour there, [rgb]. */
    fun showPick(x: Float, y: Float, rgb: Int) {
        picking = PickRing(x, y, rgb)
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

    /** The message bar shows [bold] then [rest] for a moment. */
    fun say(bold: String, rest: String) {
        message = bold to rest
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

    /** Photo: a picture from the phone's photos made a new artwork, and opened. */
    fun importPhoto(uri: android.net.Uri) = start {
        val image = readPicture(getApplication<Application>(), uri) ?: error("the picture can't be read")
        CanvasSession.fromImage(image, "Untitled Artwork") to store.newFolder(null)
    }

    /**
     * Import: files (our packages, the other app's, layered PSDs, pictures) made new artworks at the
     * gallery's start; [said] hears how many couldn't be.
     */
    fun importFiles(uris: List<android.net.Uri>, said: (Int) -> Unit) {
        val context: Application = getApplication()
        viewModelScope.launch {
            val failed = withContext(Dispatchers.IO) {
                uris.count { uri ->
                    val name = providedName(context, uri)
                    val dir = store.newFolder(null)
                    val title = name?.substringBeforeLast('.')?.trim()?.ifBlank { null } ?: "Untitled Artwork"
                    val ok = when (importKind(name, context.contentResolver.getType(uri), readHead(context, uri))) {
                        ImportKind.Psd -> copyIn(context, uri)?.let { f -> try { importPsdFile(f, dir, title) } finally { f.delete() } } ?: false
                        ImportKind.Picture -> readPicture(context, uri)?.let { image ->
                            runCatching {
                                CanvasSession.fromImage(image, title).use {
                                    it.prepareOffscreen()
                                    it.save(dir)
                                }
                            }.isSuccess
                        } ?: false
                        ImportKind.Package -> copyIn(context, uri)?.let { f -> try { importPackage(f, dir) } finally { f.delete() } } ?: false
                    }
                    if (!ok) runCatching { store.delete(dir) }
                    !ok
                }
            }
            items = withContext(Dispatchers.IO) { galleryItems(store.list(null)) }
            if (failed > 0) said(failed)
        }
    }

    /** Share: the artworks [dirs] written as [format], handed to the app the user picks; [said] hears when none could be. */
    fun shareArtworks(context: android.content.Context, dirs: Collection<String>, format: String, said: () -> Unit) {
        val names = items.associate { it.dir to it.name }
        viewModelScope.launch {
            val files = withContext(Dispatchers.IO) {
                val folder = freshShareFolder(context, "artworks")
                val taken = mutableSetOf<String>()
                dirs.mapNotNull { dir ->
                    val name = freeName(sharedArtworkName(names[dir].orEmpty()), shareExtension(format), taken).also { taken += it }
                    File(folder, name).takeIf { writeArtwork(dir, format, it) }
                }
            }
            if (files.isEmpty()) said() else shareFiles(context, files)
        }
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

    private fun start(then: () -> Unit = {}, make: () -> Pair<CanvasSession, String>) {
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
            made.first.useGradients(gradients)
            session = made.first
            guide = made.first.guide()
            reference.open(made.first)
            timeLapse.open(made.first, made.second)
            panel = null
            screen = PocketScreen.Canvas(made.second)
            then()
            changed()
        }
    }

    /** Back: an open panel closes; else the canvas saves and goes back to the gallery. False on the gallery (the app goes). */
    fun back(): Boolean {
        // what is open over the canvas closes first, the newest first
        if (menu != null || alert != null) {
            if (alert != null) alert = null else menu = null
            return true
        }
        if (replaying || canvasInfoOpen || animationSettingsOpen || frameOptionsOpen || guideEditing || crop != null || copyPasteOpen || delaysOpen || brushScalingOpen || panel != null) {
            when {
                replaying -> replaying = false
                canvasInfoOpen -> canvasInfoOpen = false
                animationSettingsOpen -> animationSettingsOpen = false
                frameOptionsOpen -> frameOptionsOpen = false
                symmetryTypeOpen -> symmetryTypeOpen = false
                guideEditing -> closeGuideEditor(false)
                crop != null -> endCrop(false)
                copyPasteOpen -> copyPasteOpen = false
                delaysOpen -> delaysOpen = false
                brushScalingOpen -> brushScalingOpen = false
                else -> open(null)
            }
            return true
        }
        val canvas = screen as? PocketScreen.Canvas ?: return false
        val s = session
        val waitFor = released
        screen = backFrom(canvas) ?: PocketScreen.Gallery
        session = null
        clusterExpanded = false
        barsBack?.cancel()
        settling?.cancel()
        guide = null
        stopPlaying()
        thumbJob?.cancel()
        animation = null
        animationFrameIds = emptyList()
        animationPlaces = emptyList()
        frameThumbs.clear()
        animationSettingsOpen = false
        frameOptionsOpen = false
        barsHidden = false
        reference.close()
        timeLapse.close()
        replaying = false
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
        const val FRAME_MS = 16L
        const val THUMBS_AFTER_MS = 150L
        val FRAME_THUMB_SIDE = 132u
        const val SETTLE_MARGIN_NS = 50_000_000L
    }
}

private val textFontsLock = Any()
private var textFontsAdded = false

/** The phone's fonts handed to the core, once a process (text laid out before them shows nothing). */
private fun addTextFontsOnce() = synchronized(textFontsLock) {
    if (!textFontsAdded) {
        addSystemTextFonts()
        textFontsAdded = true
    }
}
