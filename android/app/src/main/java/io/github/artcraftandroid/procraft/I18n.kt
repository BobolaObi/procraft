package io.github.artcraftandroid.procraft

import android.app.Application
import android.content.Context
import android.content.res.Configuration
import android.os.Build
import androidx.core.app.LocaleManagerCompat
import io.github.artcraftandroid.procraft.core.configureAppLanguage
import kotlin.properties.ReadOnlyProperty
import kotlin.reflect.KProperty

class ProCraftApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        updateLanguage(this, resources.configuration)
    }

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        updateLanguage(this, newConfig)
    }
}

private var preferred = emptyList<String>()
@Volatile private var messages = emptyMap<String, String>()

/** The core's words for languages (its catalog), a stand-in's in the JVM's tests, which have no core. */
internal var languageCatalog: (List<String>) -> Map<String, String> = { configureAppLanguage(it) }

/**
 * The language picked in the app's settings (Language) before Android 13, as AppCompat keeps it
 * there: read once, then as it is picked. Null until read. From Android 13 the system keeps it and
 * puts it in the app's configuration itself.
 */
@Volatile private var pickedBefore13: List<String>? = null

/**
 * A message's argument slot, `{0}` and on. Both braces escaped: Android's regular expressions
 * refuse a `}` standing alone (the desktop's take it), and an app that made this at its start
 * stopped there on every phone and tablet.
 */
internal val TR_SLOT = Regex("\\{([0-9]+)\\}")

/** A locale list's language tags, none empty. */
private fun tagsOf(locales: androidx.core.os.LocaleListCompat): List<String> =
    locales.toLanguageTags().split(',').map { it.trim() }.filter { it.isNotEmpty() }

/** The language picked for the app (its tags; none: the system's), as Android or AppCompat keeps it. */
internal fun pickedLanguage(context: Context): List<String> =
    runCatching { tagsOf(LocaleManagerCompat.getApplicationLocales(context)) }.getOrDefault(emptyList())

/**
 * The languages the app's words follow: the one picked in its settings or Android's (Settings ›
 * Apps › ProCraft › Language), else the system's own. Not [configuration]'s, but for want of
 * those: before Android 13 AppCompat puts a language picked into the resources the settings page
 * shares with the app, and into the default locale, where it stays after System is picked.
 */
internal fun languageTags(context: Context, configuration: Configuration): List<String> {
    val picked = if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
        pickedBefore13 ?: pickedLanguage(context).also { pickedBefore13 = it }
    } else {
        pickedLanguage(context)
    }
    if (picked.isNotEmpty()) return picked
    val system = runCatching { tagsOf(LocaleManagerCompat.getSystemLocales(context)) }.getOrDefault(emptyList())
    if (system.isNotEmpty()) return system
    val locales = configuration.locales
    return List(locales.size()) { locales[it].toLanguageTag() }
}

internal fun updateLanguage(context: Context, configuration: Configuration) {
    val tags = languageTags(context, configuration)
    if (tags == preferred) return
    messages = languageCatalog(tags)
    preferred = tags
}

/**
 * The language [tags] picked in the app's settings (none: System): the words follow at once.
 * Before Android 13 kept here for this run (AppCompat keeps it for the next), from 13 read back
 * from the system, which has it already.
 */
internal fun languagePicked(context: Context, tags: List<String>) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) pickedBefore13 = tags
    updateLanguage(context, context.applicationContext.resources.configuration)
}

/** The languages the words are in now. */
internal fun languageShown(): List<String> = preferred

/**
 * The language an activity's interface was made in. Back in sight with the words in another (one
 * picked in the settings meanwhile, before Android 13, where the system doesn't make the activity
 * again for it), the activity is made again in that one: its model, and the artwork open, stay.
 */
internal class LanguageFollower(private val activity: android.app.Activity) {
    /** The languages the interface was made in. */
    var madeIn = emptyList<String>()
        private set

    /** As the interface is made (onCreate): in the language picked for the app, else the system's. */
    fun made() {
        updateLanguage(activity, activity.resources.configuration)
        madeIn = languageShown()
    }

    /** Back in sight (onRestart): made again if the language changed meanwhile; whether it is. */
    fun backInSight(): Boolean = (languageShown() != madeIn).also { if (it) activity.recreate() }
}

/** Forgets the language as a new run starts without it: the tests' runs. */
internal fun forgetLanguage() {
    pickedBefore13 = null
    preferred = emptyList()
    messages = emptyMap()
}

internal fun tr(source: String): String = messages[source] ?: source

internal fun message(source: String): String = source

internal fun <T> localized(table: () -> T): ReadOnlyProperty<Any?, T> = object : ReadOnlyProperty<Any?, T> {
    private var cached: Pair<Map<String, String>, T>? = null

    override fun getValue(thisRef: Any?, property: KProperty<*>): T {
        val language = messages
        val previous = cached
        if (previous != null && previous.first === language) return previous.second
        return table().also { cached = language to it }
    }
}

internal fun tr(source: String, vararg args: Any?): String =
    TR_SLOT.replace(tr(source)) { match ->
        val index = match.groupValues[1].toIntOrNull()
        if (index != null && index < args.size) args[index].toString() else match.value
    }
