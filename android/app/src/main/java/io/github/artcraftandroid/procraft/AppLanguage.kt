package io.github.artcraftandroid.procraft

import android.content.Context
import androidx.appcompat.app.AppCompatDelegate
import androidx.core.os.LocaleListCompat

/**
 * The settings page's Language row: System (the system's language, as the app starts out), or a
 * language picked for the app alone. AppCompat sets it: from Android 13 as the system's own
 * language for the app (Settings › Apps › ProCraft › Language shows and changes the same), before
 * that kept by AppCompat itself (`autoStoreLocales`). An AppCompat activity must be in use as it
 * is picked: the settings page is one.
 */
internal object AppLanguage {
    /**
     * Picks [tag] (null: System). The words follow at once; the settings page is made again in
     * them, and the canvas and Pocket as each shows again (their model, and the artwork open, kept).
     */
    fun pick(context: Context, tag: String?) {
        val tags = listOfNotNull(tag?.trim()?.takeIf { it.isNotEmpty() })
        AppCompatDelegate.setApplicationLocales(LocaleListCompat.forLanguageTags(tags.joinToString(",")))
        languagePicked(context, tags)
    }
}
