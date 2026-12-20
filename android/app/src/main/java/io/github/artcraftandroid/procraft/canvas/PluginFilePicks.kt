package io.github.artcraftandroid.procraft.canvas

import io.github.artcraftandroid.procraft.core.PluginPick

/** A version 2 plugin's ask for the system's file pickers: the plugin, and the number its answer goes back under. */
sealed interface PluginFileAsk {
    val plugin: String
    val request: ULong

    /** Files picked for it, as [pick] says (files.pick). */
    data class Pick(override val plugin: String, override val request: ULong, val pick: PluginPick) : PluginFileAsk

    /** Its own file at [path] saved where the person chooses, [name] offered (files.save). */
    data class Save(override val plugin: String, override val request: ULong, val path: String, val name: String) : PluginFileAsk
}

/**
 * Version 2 plugins' asks for the system's file pickers, for both interfaces: one picker at a time, on
 * the main thread, every ask answered once ([answer]): with what was picked (the place to save to, for a
 * save), or nothing when it was cancelled, nothing could show, or another ask's picker shows.
 */
class PluginFilePicks<T : Any>(private val answer: (ask: PluginFileAsk, picked: List<T>) -> Unit) {
    /** Shows the picker for an ask, true if it opened; null while there is none to show (no activity). */
    var opener: ((PluginFileAsk) -> Boolean)? = null

    /** The ask the picker shows for, until it answers. */
    private var asking: PluginFileAsk? = null

    /** Whether the picker shows for an ask. */
    val showing: Boolean get() = asking != null

    /** [ask]'s picker shown; answered with nothing at once if it can't be. */
    fun ask(ask: PluginFileAsk) {
        if (asking != null) {
            answer(ask, emptyList())
            return
        }
        asking = ask
        val opened = runCatching { opener?.invoke(ask) == true }.getOrDefault(false)
        if (!opened) picked(emptyList())
    }

    /** What the picker gave for the ask it showed for (none: cancelled). Nothing if none waits. */
    fun picked(files: List<T>) {
        val ask = asking ?: return
        asking = null
        answer(ask, files)
    }

    companion object {
        private val MIME = Regex("""(\*/\*|[a-z0-9][a-z0-9!#$&^_.+-]*/(\*|[a-z0-9][a-z0-9!#$&^_.+-]*))""")

        /** The types the picker takes for a plugin's [accept] list: its MIME types, cleaned, or any file if it names none (an extension names no type here). */
        fun types(accept: List<String>): Array<String> {
            val types = accept.map { it.trim().lowercase() }.filter { MIME.matches(it) }.distinct()
            val others = accept.any { it.trim().startsWith(".") }
            return if (types.isEmpty() || others || "*/*" in types) arrayOf("*/*") else types.toTypedArray()
        }

        /** The name a picked file is told by: the one its provider shows, else "file". */
        fun shownName(name: String?): String = name?.trim()?.takeIf { it.isNotEmpty() && '\u0000' !in it } ?: "file"
    }
}
