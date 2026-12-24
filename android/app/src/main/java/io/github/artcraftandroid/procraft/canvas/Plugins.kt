package io.github.artcraftandroid.procraft.canvas

import android.content.Context
import android.content.SharedPreferences
import io.github.artcraftandroid.procraft.core.Plugins
import io.github.artcraftandroid.procraft.message
import io.github.artcraftandroid.procraft.tr
import io.github.artcraftandroid.procraft.core.PluginsInterface
import java.io.File

/** The plugins kept in the app's folder, those the app comes with added there first if it never added them, each value as kept in [prefs], the interface settings: a key nothing has is passed over. */
fun keptPlugins(context: Context, prefs: SharedPreferences): Plugins =
    Plugins.withBundled(File(context.filesDir, "plugins").path).also { plugins -> readKeptValues(plugins, prefs.all) }

/** Each of the [kept] values (the interface settings) told to [plugins]: a key no plugin has is passed over. */
fun readKeptValues(plugins: PluginsInterface, kept: Map<String, *>) {
    kept.forEach { (key, value) -> plugins.readKept(key, value.toString()) }
}

/**
 * The one plugin store both interfaces use, the full one and the phone's: the plugins in the app's
 * folder (`filesDir/plugins`), their on or off and their values kept in the interface settings
 * ([PREFS]), the folders picked for them reached through the system's document trees. One for the
 * process, so a switch between the interfaces keeps the plugins, whether each is on, and their
 * settings as they were.
 */
object PluginStore {
    /** The settings file the plugins' values are kept in, both interfaces'. */
    const val PREFS = "interface"

    private val once = Once<Plugins>()

    fun prefs(context: Context): SharedPreferences = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    /** The store, made the first time either interface asks. */
    fun plugins(context: Context): Plugins = once.get {
        val app = context.applicationContext
        keptPlugins(app, prefs(app)).also { it.useFolderAccess(SystemFolders(app), File(app.cacheDir, "folders").path) }
    }

    private val registryOnce = Once<io.github.artcraftandroid.procraft.core.PluginRegistry>()

    /** The plugin store's list and downloads over [plugins] (Browse on the Plugins page), its files in `filesDir/plugin-store`; one for the process, as the plugins are. */
    fun registry(context: Context): io.github.artcraftandroid.procraft.core.PluginRegistry = registryOnce.get {
        val app = context.applicationContext
        io.github.artcraftandroid.procraft.core.PluginRegistry(plugins(app), File(app.filesDir, "plugin-store").path, AndroidRegistryNetwork)
    }
}

/** A thing made once, the first time it is asked for, then the same one every time. */
class Once<T : Any> {
    @Volatile private var made: T? = null

    fun get(make: () -> T): T = made ?: synchronized(this) { made ?: make().also { made = it } }
}

/** A plugin's values as both interfaces keep them in the interface settings, so each reads what the other kept. */
object PluginValues {
    fun keepOn(prefs: SharedPreferences, onKey: String, on: Boolean) = prefs.edit().putBoolean(onKey, on).apply()

    /** A plugin turned off as broken, kept as off on the disk before this returns (not for the main thread); false if it couldn't be. */
    fun keepOffNow(prefs: SharedPreferences, onKey: String): Boolean = prefs.edit().putBoolean(onKey, false).commit()

    fun keepSwitch(prefs: SharedPreferences, key: String, on: Boolean) = prefs.edit().putBoolean(key, on).apply()

    /** A texture control's value as it landed. */
    fun keepTexture(prefs: SharedPreferences, key: String, value: Int) = prefs.edit().putInt(key, value).apply()

    /** A slider's value as it landed: a count kept as a whole number. */
    fun keepSlider(prefs: SharedPreferences, slider: io.github.artcraftandroid.procraft.core.PluginSlider, landed: Float) {
        val edit = prefs.edit()
        if (io.github.artcraftandroid.procraft.core.pluginSliderWhole(slider)) edit.putInt(slider.key, kotlin.math.round(landed).toInt()) else edit.putFloat(slider.key, landed)
        edit.apply()
    }

    /** Controls [changed] other than on their cards (a menu's choice, a plugin's own code), kept as the card keeps them. */
    fun keepControls(prefs: SharedPreferences, changed: List<io.github.artcraftandroid.procraft.core.PluginControl>) {
        if (changed.isEmpty()) return
        val edit = prefs.edit()
        for (c in changed) {
            when (c) {
                is io.github.artcraftandroid.procraft.core.PluginControl.Switch -> edit.putBoolean(c.control.key, c.control.on)
                is io.github.artcraftandroid.procraft.core.PluginControl.Slider ->
                    if (io.github.artcraftandroid.procraft.core.pluginSliderWhole(c.control)) edit.putInt(c.control.key, kotlin.math.round(c.control.value).toInt()) else edit.putFloat(c.control.key, c.control.value)
                is io.github.artcraftandroid.procraft.core.PluginControl.Texture -> edit.putInt(c.control.key, c.control.value)
                is io.github.artcraftandroid.procraft.core.PluginControl.File, is io.github.artcraftandroid.procraft.core.PluginControl.Folder, is io.github.artcraftandroid.procraft.core.PluginControl.Colour -> Unit
            }
        }
        edit.apply()
    }

    /** What a removed plugin kept, forgotten. */
    fun forget(prefs: SharedPreferences, keys: List<String>) {
        val edit = prefs.edit()
        keys.forEach(edit::remove)
        edit.apply()
    }

    /** The plugins safe mode switched off, kept off. */
    fun keepOff(prefs: SharedPreferences, keys: List<String>) {
        if (keys.isNotEmpty()) prefs.edit().apply { keys.forEach { putBoolean(it, false) } }.apply()
    }
}

/** The plain words for a part of a plugin an interface lacks, by the name [Plugins.reach] gives it. */
fun partWords(name: String): String = PART_WORDS[name]?.let { tr(it) } ?: name.replace('_', ' ')

private val PART_WORDS = mapOf(
    "floating_panels" to message("floating panels"), "pin_panels" to message("panels that stay open"), "panel_layout" to message("panel layout"),
    "key_shortcut" to message("keyboard shortcuts"), "interface_scale" to message("interface size"), "interface_part_scale" to message("part sizes"),
    "keep_clear" to message("room for the status bar"), "slider_look" to message("slider look"), "picker" to message("the Classic picker"),
    "colour_triangle" to message("the colour triangle"), "colour_panel" to message("colour panel steps"),
    "floating_picker_only" to message("the floating colour window"), "randomise_brush" to message("Randomize"), "stroke_sound" to message("brush sounds"),
    "inbetween" to message("In-between frames"), "brush_preview_colour" to message("brush preview colours"), "layer_label" to message("layer labels"),
    "reference_windows" to message("several Reference windows"), "hide_notices" to message("hiding notices"), "hide_undo_notice" to message("hiding undo notices"),
    "pen" to message("pen buttons"), "adjustments" to message("the Adjustments menu"), "layer" to message("layer options"), "layers" to message("Layers panel rows"),
    "frame" to message("frame options"), "canvas" to message("the Canvas tab"), "filters" to message("filters"), "layer_kinds" to message("kinds of layer"),
    "kinds" to message("kinds of artwork"), "brush_controls" to message("brush studio rows"), "menu" to message("its menu"), "keys" to message("keys"),
)

/**
 * The line a plugin's card shows for how much of it interface [here] has ([fit], from
 * [Plugins.reach]): what it lacks named in plain words; none when the Full interface has all of it.
 */
fun reachWords(fit: io.github.artcraftandroid.procraft.core.PluginFit, here: io.github.artcraftandroid.procraft.core.PluginInterface): String? {
    val pocket = here == io.github.artcraftandroid.procraft.core.PluginInterface.POCKET
    val other = if (pocket) tr("Full") else tr("Pocket")
    if (fit.madeFor.isNotEmpty() && here !in fit.madeFor) return tr("Made for the {0} interface.", other)
    val lacking = fit.lacking.joinToString(", ") { partWords(it) }
    return when (fit.reach) {
        io.github.artcraftandroid.procraft.core.PluginReach.ALL -> if (pocket) tr("Works in Pocket.") else null
        io.github.artcraftandroid.procraft.core.PluginReach.PART -> tr("Some of it needs the {0} interface: {1}.", other, lacking)
        io.github.artcraftandroid.procraft.core.PluginReach.NOTHING ->
            if (lacking.isEmpty()) tr("Needs the {0} interface.", other) else tr("Needs the {0} interface: {1}.", other, lacking)
    }
}
