package io.github.artcraftandroid.procraftpocket

import android.content.SharedPreferences
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import io.github.artcraftandroid.procraft.tr
import androidx.compose.runtime.setValue
import io.github.artcraftandroid.procraft.canvas.PluginValues
import io.github.artcraftandroid.procraft.core.ArtworkStore
import androidx.compose.ui.graphics.asImageBitmap
import io.github.artcraftandroid.procraft.core.CanvasSessionInterface
import io.github.artcraftandroid.procraft.core.DrawnPanel
import io.github.artcraftandroid.procraft.core.DrawnPointer
import io.github.artcraftandroid.procraft.core.FolderBroughtIn
import io.github.artcraftandroid.procraft.core.NoticeKind
import io.github.artcraftandroid.procraft.core.PluginBrushControl
import io.github.artcraftandroid.procraft.core.PluginControl
import io.github.artcraftandroid.procraft.core.PluginFit
import io.github.artcraftandroid.procraft.core.PluginInfo
import io.github.artcraftandroid.procraft.core.PluginInterface
import io.github.artcraftandroid.procraft.core.PluginOffer
import io.github.artcraftandroid.procraft.core.PluginPanel
import io.github.artcraftandroid.procraft.core.PluginPicture
import io.github.artcraftandroid.procraft.core.PluginPlace
import io.github.artcraftandroid.procraft.core.PluginReach
import io.github.artcraftandroid.procraft.core.PluginSlider
import io.github.artcraftandroid.procraft.core.Plugins
import io.github.artcraftandroid.procraft.core.WebAnswer
import io.github.artcraftandroid.procraft.core.WebPanel
import io.github.artcraftandroid.procraft.ui.WebPanelHost

/**
 * The hooks this interface has no part for, as manifests name them: the tablet's floating and
 * pinned panels and its layout, its hardware keys, its size and part sizes, keeping clear of the
 * status bar and its slider look; and the floating colour window, which the phone has none of.
 * Every hook the core knows is here or in [POCKET_HOOKS] (a test holds that).
 */
val POCKET_LACKS_HOOKS = listOf(
    "floating_panels", "pin_panels", "panel_layout", "key_shortcut",
    "interface_scale", "interface_part_scale", "keep_clear", "slider_look",
    "floating_picker_only",
)

/**
 * The hooks that reach Pocket: those the core runs on the canvas once it goes by the plugins
 * (strokes, fills, picks, pastes, guides, the view, paper, gestures, the surround, saves), the
 * gallery's bring-in as it shows ([PocketPlugins.bringIn]), time-lapse exports
 * ([PocketPlugins.videoExported]), the brush studio's Randomise ([studioRandomises]), the
 * layers' labels down their rows' left edges, Classic's square as a picker plugin draws it or as
 * a triangle ([classicSquare]), the message bar's notices a plugin hides ([noticeShows]),
 * In-between in a frame's options ([framePluginRows]), the strokes' sound ([makesStrokeSound]), the
 * library's sample strokes in a plugin's colour ([previewTints]), the colour panel's steps and
 * colour before ([colourSteps], [colourBefore]), and how many Reference windows may be open
 * ([referenceWindowsLet]).
 */
val POCKET_HOOKS = listOf(
    "position", "pick_layer", "paste_mask", "fill_mask", "fill_all_layers", "radial_segments", "opacity_together",
    "quickshape_curve", "stroke_kept", "layer_added", "gesture_lock", "view_look", "paper", "pressure",
    "surround_picture", "interface_colour", "stroke_fill", "view_dim_others", "view_smooth", "artwork_saved",
    "gallery_opened", "video_exported", "randomise_brush", "layer_label", "picker", "colour_triangle",
    "hide_notices", "hide_undo_notice", "inbetween", "stroke_sound", "brush_preview_colour", "colour_panel",
    "reference_windows",
)

/**
 * Whether the message bar tells a notice of [kind]: one of something gone wrong always; what undo or redo did, or
 * something done, unless a plugin hides it (a plugin that fails to say hides nothing).
 */
fun noticeShows(p: Plugins, kind: NoticeKind): Boolean = kind == NoticeKind.PROBLEM || runCatching { p.showsNotice(kind) }.getOrDefault(true)

/** Whether a plugin has the colour panel's Value lines step one unit at a tap on either end; a plugin that fails to say has them not. */
fun colourSteps(p: Plugins): Boolean = runCatching { p.colourSteps() }.getOrDefault(false)

/** Whether a plugin has the colour panel's swatch show the colour as the panel opened beside the colour now; a plugin that fails to say has it not. */
fun colourBefore(p: Plugins): Boolean = runCatching { p.colourBefore() }.getOrDefault(false)

/** How many Reference windows may be open at once, as the plugins on say (1 to 8); 1 when they fail to say. */
fun referenceWindowsLet(p: Plugins): Int = runCatching { p.referenceWindows().toInt() }.getOrDefault(1).coerceIn(1, 8)

/** Whether a plugin that is on makes the sound of the stroke being drawn, so the canvas is heard; a plugin that fails to say makes none. */
fun makesStrokeSound(p: Plugins): Boolean = runCatching { p.makesStrokeSound() }.getOrDefault(false)

/** Whether a plugin that is on sets brushes at random, so the brush studio shows Randomise; a plugin that fails to say counts as no. */
fun studioRandomises(p: Plugins): Boolean = runCatching { p.randomisesBrushes() }.getOrDefault(false)

/** The places this interface shows no plugin action in: the phone has no pen buttons. */
val POCKET_LACKS_PLACES = listOf(PluginPlace.PEN)

/**
 * The other parts of a plugin this interface has none of: keys, the phone having no hardware keys
 * (its filters show in Adjustments, its kinds of layer in Layers' +, its kinds of artwork in the
 * gallery's New canvas, its brush rows in the studio's Properties, its menu at Classic's corner).
 */
val POCKET_LACKS_PARTS = listOf("keys")

/** The kinds of artwork the plugins on make, for the gallery's New canvas; none while none does, or the plugins fail to say. */
fun artworkKinds(p: Plugins): List<io.github.artcraftandroid.procraft.core.PluginKind> = runCatching { p.kinds() }.getOrDefault(emptyList())

/**
 * [s] just opened from its folder: a plugin's own artwork goes to its plugin in [p] (on), so strokes go to it again;
 * not while safe mode's question is [asking] (its plugins run once it's answered). True if it went to its plugin; else
 * it shows what it last drew, and takes strokes as any other.
 */
fun openWithPlugin(s: CanvasSessionInterface, p: Plugins, asking: Boolean): Boolean =
    !asking && runCatching { s.pluginKind() != null && s.openPluginArtwork(p) }.getOrDefault(false)

/** The rows the plugins that are on (and work) add to the brush studio, each kept with the brush. */
fun pocketBrushControls(list: List<PluginInfo>): List<PluginBrushControl> = list.filter { it.on && it.problem == null }.flatMap { it.brushControls }

/**
 * Pocket's side of the one plugin store both interfaces use ([plugins], its values kept in
 * [prefs], the interface settings the Full interface keeps them in): what Prefs › Plugins lists and
 * changes, the files offered to it, Restricted mode, safe mode, and the panel a plugin's action
 * shows. Lines about files it refused go to [log]. [changed] hears every change, so the open
 * canvas goes by the plugins again.
 */
class PocketPlugins(
    val plugins: Plugins,
    private val prefs: SharedPreferences,
    private val keepSlider: (SharedPreferences, PluginSlider, Float) -> Unit = PluginValues::keepSlider,
    private val log: (String) -> Unit,
) {
    var changed: () -> Unit = {}

    /** The plugins, as their page shows them. */
    var list by mutableStateOf(plugins.plugins())
        private set

    /** Restricted mode: while it's on, plugins from outside the app don't run. */
    var restricted by mutableStateOf(plugins.restricted())
        private set

    /** Restricted mode being turned off, while its warning asks first. */
    var askingRestrictedOff by mutableStateOf(false)
        private set

    /** What to ask on this start, if the app last ended in front with plugins running: whether to start with them off. */
    var safeModeOffer by mutableStateOf(plugins.safeModeOffer())
        private set

    /** A plugin file waiting on its question, and what it holds. */
    var offer by mutableStateOf<PluginOffer?>(null)
        private set
    private var offered: ByteArray? = null

    /** The panel a plugin's action showed, while it is open. */
    var panel by mutableStateOf<PluginPanel?>(null)
        private set

    /** The panel a plugin draws itself, while it shows (none while a panel of rows does). */
    var drawnPanel by mutableStateOf<DrawnPanel?>(null)
        private set

    /** Its pictures' images, decoded once, by plugin and path (null: none, or it doesn't decode). */
    private val drawnImages = HashMap<String, androidx.compose.ui.graphics.ImageBitmap?>()

    /** The panel of a plugin's own page, while it shows (none while a panel of rows or a drawn one does). */
    var webPanel by mutableStateOf<WebPanel?>(null)
        private set

    /** What the web panel's page reaches, through the store: a plugin that fails answers nothing and lets the page go nowhere. */
    val webHost: WebPanelHost = object : WebPanelHost {
        override fun request(url: String): WebAnswer = runCatching { plugins.webPanelRequest(url) }.getOrDefault(WebAnswer.Blocked)

        override fun navigates(url: String): Boolean = runCatching { plugins.webPanelNavigates(url) }.getOrDefault(false)

        override fun loading() {
            runCatching { plugins.webPanelLoading() }
        }

        override fun loaded(): List<String> = runCatching { plugins.webPanelLoaded() }.getOrDefault(emptyList())

        override fun message(text: String) {
            runCatching { plugins.webPanelMessage(text) }
        }

        override var runs: ((List<String>) -> Unit)? = null
    }

    private val reaches = HashMap<String, PluginFit>()

    init {
        // what app.interface answers plugins while this interface shows
        runCatching { plugins.setInterface(PluginInterface.POCKET) }
    }

    /** How much of [info] this interface has, and what of it it lacks (asked once for each version). */
    fun reach(info: PluginInfo): PluginFit = reaches.getOrPut("${info.id} ${info.version}") {
        runCatching { plugins.reach(info.id, PluginInterface.POCKET, POCKET_LACKS_HOOKS, POCKET_LACKS_PLACES, POCKET_LACKS_PARTS) }
            .getOrDefault(PluginFit(PluginReach.ALL, emptyList(), emptyList()))
    }

    /**
     * What the plugins bring in from a folder of theirs as the gallery shows, into [store] (a long
     * call, not for the main thread): none if it failed.
     */
    fun bringIn(store: ArtworkStore): FolderBroughtIn? = runCatching { plugins.galleryOpened(store) }.getOrNull()

    /** A time-lapse video of the artwork [name] was exported to [path]: a copy for the folder a plugin keeps them in, if one does. */
    fun videoExported(path: String, name: String) {
        runCatching { plugins.videoExported(path, name) }
    }

    /** The list read again: a plugin may have stopped on a stroke since. */
    fun read() {
        list = plugins.plugins()
    }

    private fun after() {
        read()
        changed()
    }

    /** [s] goes by the plugins that reach a canvas: their brush engines, layer kinds, filters and hooks. */
    fun apply(s: CanvasSessionInterface) = s.usePlugins(plugins)

    fun setOn(info: PluginInfo, on: Boolean) {
        if (!plugins.setOn(info.id, on)) return
        PluginValues.keepOn(prefs, info.onKey, on)
        after()
    }

    fun setSwitch(key: String, on: Boolean) {
        if (!plugins.setSwitch(key, on)) return
        PluginValues.keepSwitch(prefs, key, on)
        after()
    }

    fun setSlider(slider: PluginSlider, value: Float) {
        val landed = plugins.setSlider(slider.key, value) ?: return
        keepSlider(prefs, slider, landed)
        // its new value put in the list, rather than every plugin read again at each step
        if (!landedOn(slider.key, landed)) read()
        changed()
    }

    /** Slider [key] shows [value] in the list; false if no plugin's card has it. */
    private fun landedOn(key: String, value: Float): Boolean {
        val changed = changedIn(list, { it is PluginControl.Slider && it.control.key == key }) { c ->
            if (c is PluginControl.Slider) PluginControl.Slider(c.control.copy(value = value)) else c
        }
        if (changed != null) list = changed
        return changed != null
    }

    /** A plugin's colour [key] set on the wheel ([hue], [saturation] and [brightness], 0 to 1 each): the sliders it stands for kept as set on the card. */
    fun setColour(key: String, hue: Float, saturation: Float, brightness: Float) {
        val set = plugins.setColour(key, hue, saturation, brightness)
        if (set.isEmpty()) return
        for (c in set) if (c is PluginControl.Slider) keepSlider(prefs, c.control, c.control.value)
        // as a slider's: put in the list, rather than every plugin read again at each step
        val landed = withColour(list, key, set)
        if (landed != null) list = landed else read()
        changed()
    }

    /** A picture's [bytes] (called [name]) kept for a plugin's file control [key]; false if it can't be used. A long call, not for the main thread. */
    fun keepPicture(key: String, name: String, bytes: ByteArray): Boolean = runCatching { plugins.setPictureFile(key, name, bytes) }.getOrDefault(false)

    /** A sound ([wav], called [name]) kept for a plugin's file control [key]; false if it can't be used. A long call, not for the main thread. */
    fun keepSound(key: String, name: String, wav: ByteArray): Boolean = runCatching { plugins.setSoundFile(key, name, wav) }.getOrDefault(false)

    /** A folder at [location] (shown as [name]) kept for a plugin's folder control [key]; false if it can't be used. */
    fun keepFolder(key: String, location: String, name: String): Boolean = runCatching { plugins.setFolder(key, location, name) }.getOrDefault(false)

    /** After a file or folder was kept (off the main thread): the list read again and the canvas told. */
    fun filesKept() = after()

    /**
     * A plugin's texture control [key] set to [value] (a grain's place among the app's grains, 0 for none, below 0 one
     * of the plugin's own pictures), kept as the Full interface keeps it; false if no texture has that key.
     */
    fun setTexture(key: String, value: Int): Boolean {
        val landed = runCatching { plugins.setTexture(key, value) }.getOrNull() ?: return false
        PluginValues.keepTexture(prefs, key, landed)
        after()
        return true
    }

    /** The picture picked for a plugin's file control [key], [side] pixels across at most, for a texture's tile; none while none is. A long call, not for the main thread. */
    fun pictureThumbnail(key: String, side: UInt = 256u): PluginPicture? = runCatching { plugins.pictureThumbnail(key, side) }.getOrNull()

    /** A plugin's file or folder control [key] lets its file or folder go. */
    fun clearFile(key: String) {
        if (runCatching { plugins.clearFile(key) }.getOrDefault(false)) after()
    }

    /** A choice picked from a plugin's menu: the controls it set kept as the card keeps them. */
    fun choose(key: String) = keep(plugins.choose(key))

    /** Controls a plugin set itself, kept as the card keeps them. */
    fun keep(changed: List<PluginControl>) {
        if (changed.isEmpty()) return
        PluginValues.keepControls(prefs, changed)
        after()
    }

    /**
     * A plugin file's [bytes] (none: it couldn't be read) offered from [from]: nothing in it runs
     * and nothing is kept until it is accepted. One that can't come in logs one line ([refused]
     * makes it from why) and answers what to say.
     */
    fun offerFile(bytes: ByteArray?, from: String, refused: (why: String) -> String): String? {
        if (bytes == null) {
            log(refused("it can't be read")) // i18n: literal
            return tr("This file can't be read.")
        }
        val o = plugins.inspect(bytes)
        o.refused?.let { why ->
            log(refused(why))
            return why
        }
        offered = bytes
        offer = o
        return null
    }

    fun decline() {
        offered = null
        offer = null
    }

    /** Imports the file asked about; it shows at once. What to say, if anything. */
    fun accept(): String? {
        val bytes = offered
        decline()
        val said = bytes?.let(plugins::install)
        after()
        return said
    }

    /** Removes an imported plugin, its folder and its values; what to say if it couldn't be. */
    fun remove(info: PluginInfo): String? {
        val forget = plugins.remove(info.id) ?: return tr("This plugin couldn't be removed.")
        PluginValues.forget(prefs, forget)
        after()
        return null
    }

    /** Restricted mode turned [on] or off; off asks first unless [sure]. */
    fun changeRestricted(on: Boolean, sure: Boolean = false) {
        if (!on && !sure) {
            askingRestrictedOff = true
            return
        }
        askingRestrictedOff = false
        plugins.setRestricted(on)
        restricted = plugins.restricted()
        after()
    }

    fun cancelRestrictedOff() {
        askingRestrictedOff = false
    }

    /** The answer to [safeModeOffer]: [turnOff] switches those plugins off, kept off. */
    fun answerSafeMode(turnOff: Boolean) {
        PluginValues.keepOff(prefs, plugins.answerSafeMode(turnOff))
        safeModeOffer = null
        after()
    }

    /** After a plugin ran (an action, a panel's row, its own thread): its panel (of rows or drawn), the controls it set, the list. */
    fun ran() {
        panel = plugins.panel()
        readDrawn()
        readWeb()
        keep(plugins.takeControlsSet())
        read()
    }

    fun closePanel() {
        plugins.closePanel()
        panel = null
        readDrawn()
        readWeb()
    }

    /** The web panel read again, and what its plugin posted to its page handed to it while it is there. */
    private fun readWeb() {
        webPanel = runCatching { plugins.webPanel() }.getOrNull()
        val scripts = runCatching { plugins.takeWebScripts() }.getOrDefault(emptyList())
        if (scripts.isNotEmpty()) webHost.runs?.invoke(scripts)
    }

    /** The drawn panel read again: a new picture, size or title, or gone (its images let go with it). */
    private fun readDrawn() {
        drawnPanel = runCatching { plugins.drawnPanel() }.getOrNull()
        if (drawnPanel == null) drawnImages.clear()
    }

    /** A touch on the drawn panel, at ([x], [y]) in its points, with a pen's [pressure]: told to its plugin. */
    fun touchDrawn(pointer: DrawnPointer, x: Float, y: Float, pressure: Float?) {
        runCatching { plugins.drawnPanelPointer(pointer, x, y, pressure) }
    }

    /** The size the drawn panel is laid out at, in points: its plugin draws for it. */
    fun sizeDrawn(width: Float, height: Float) {
        runCatching { plugins.drawnPanelSize(width, height) }
    }

    /** Image [asset] of plugin [plugin], whose drawn panel shows, decoded ([decode]) once and kept. */
    fun drawnImage(
        plugin: String,
        asset: String,
        decode: (ByteArray) -> androidx.compose.ui.graphics.ImageBitmap? = ::decodedImage,
    ): androidx.compose.ui.graphics.ImageBitmap? {
        val key = "$plugin/$asset"
        // one that doesn't decode is kept as none, not asked for again
        if (key in drawnImages) return drawnImages[key]
        return runCatching { plugins.drawnPanelImage(asset) }.getOrNull()?.let(decode).also { drawnImages[key] = it }
    }
}

/** A picture file's [bytes] decoded, as Compose shows one; none if they don't decode. */
fun decodedImage(bytes: ByteArray): androidx.compose.ui.graphics.ImageBitmap? =
    android.graphics.BitmapFactory.decodeByteArray(bytes, 0, bytes.size)?.asImageBitmap()

/** How wide a panel a plugin draws or shows its page in, asked [asked] points across, is laid out in [room] points: as asked, unless the room is less. */
fun pluginPanelWidth(asked: Float, room: Float): Float = if (room > 0f && room < asked) room else asked

/** The log's one line for a plugin file not taken, from [from]: the core's, or a plain one where it can't say. */
fun refusedLine(from: String, name: String?, size: Long?, head: ByteArray, why: String): String =
    runCatching { io.github.artcraftandroid.procraft.core.importRefusedLine(from, name, size?.toULong(), head, listOf("plugins"), why, null) }
        .getOrElse { "import refused, from $from: \"$name\"; tried plugins; $why" } // i18n: literal

/** The plugins [list] with each control [which] picks made what [change] makes of it, on its plugin's card and under its feature there; none if no plugin's card has one. */
fun changedIn(list: List<PluginInfo>, which: (PluginControl) -> Boolean, change: (PluginControl) -> PluginControl): List<PluginInfo>? {
    if (list.none { it.controls.any(which) }) return null
    val changed = { controls: List<PluginControl> -> if (controls.none(which)) controls else controls.map { if (which(it)) change(it) else it } }
    return list.map { info ->
        if (info.controls.none(which)) info
        else info.copy(controls = changed(info.controls), features = info.features.map { f -> if (f.controls.none(which)) f else f.copy(controls = changed(f.controls)) })
    }
}
