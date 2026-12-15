package io.github.artcraftandroid.procraft

import android.app.Application
import android.content.ComponentName
import android.content.pm.PackageManager
import android.os.Bundle
import android.os.LocaleList
import android.os.Looper
import androidx.activity.ComponentActivity
import androidx.activity.viewModels
import androidx.appcompat.app.AppCompatActivity
import androidx.appcompat.app.AppCompatDelegate
import androidx.core.app.LocaleManagerCompat
import androidx.core.os.LocaleListCompat
import androidx.lifecycle.ViewModel
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/**
 * The settings page's Language row on a German tablet: a language picked shows at once and stays
 * the app's for the next run, before Android 13 kept by AppCompat, from 13 as Android's own
 * language for the app (which its Settings › Apps › ProCraft › Language changes too); System
 * follows the system's again; and the canvas, out of sight as it was picked, is made again in it
 * when it shows, its model (and the artwork open) kept. The core's words stand in as [WORDS].
 */
@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, qualifiers = "de-rDE")
class AppLanguageTest {
    private val app: Application get() = RuntimeEnvironment.getApplication()

    /** The settings page as far as its Language row goes: an AppCompat activity in its theme. */
    class SettingsPage : AppCompatActivity() {
        override fun onCreate(savedInstanceState: Bundle?) {
            setTheme(R.style.Theme_ProCraftSettings)
            super.onCreate(savedInstanceState)
            setContentView(android.widget.FrameLayout(this))
        }
    }

    /** What the canvas keeps through the activity being made again: the artwork open. */
    class Kept : ViewModel() {
        var artwork: String? = null
    }

    /** The canvas as far as its language goes: made in one, and again in another as MainActivity is. */
    class Canvas : ComponentActivity() {
        val kept: Kept by viewModels()
        private val language = LanguageFollower(this)

        /** What the interface says, in the language it was made in. */
        var says = ""

        override fun onCreate(savedInstanceState: Bundle?) {
            super.onCreate(savedInstanceState)
            language.made()
            says = tr("Layers")
        }

        override fun onRestart() {
            super.onRestart()
            language.backInSight()
        }
    }

    @Before
    fun catalog() {
        languageCatalog = { tags ->
            tags.asSequence().map { it.substringBefore('-').lowercase() }.takeWhile { it != "en" }.firstNotNullOfOrNull { WORDS[it] } ?: emptyMap()
        }
        forgetLanguage()
        updateLanguage(app, app.resources.configuration)
    }

    @After
    fun system() {
        AppCompatDelegate.setApplicationLocales(LocaleListCompat.getEmptyLocaleList())
        forgetLanguage()
    }

    @Test
    @Config(sdk = [32])
    fun before_android_13_a_language_picked_shows_at_once_and_appcompat_keeps_it_for_the_next_run() {
        assertEquals("the German system's words", "Ebenen", tr("Layers"))
        val page = Robolectric.buildActivity(SettingsPage::class.java).setup()

        AppLanguage.pick(page.get(), "fr")
        assertEquals("at once", "Calques", tr("Layers"))
        idle()
        waitUntil("AppCompat keeps French") { kept() == "fr" }
        // the next run: no French until it is read back from what AppCompat kept
        forgetLanguage()
        updateLanguage(app, app.resources.configuration)
        assertEquals("the next run", "Calques", tr("Layers"))

        // System: the German system's words again, now and in the next run
        AppLanguage.pick(page.get(), null)
        assertEquals("System at once", "Ebenen", tr("Layers"))
        idle()
        waitUntil("AppCompat keeps none") { kept() == "" }
        forgetLanguage()
        updateLanguage(app, app.resources.configuration)
        assertEquals("System in the next run", "Ebenen", tr("Layers"))
    }

    @Test
    @Config(sdk = [35])
    fun from_android_13_the_pick_is_android_s_own_language_for_the_app() {
        val page = Robolectric.buildActivity(SettingsPage::class.java).setup()
        // AppCompat's one look, on a thread of its own, for a language it kept before Android 13 to
        // hand to Android (none here): over before the pick, which it would otherwise race
        val handedOver = ComponentName(app, "androidx.appcompat.app.AppLocalesMetadataHolderService")
        waitUntil("AppCompat looked for a language to hand over", required = false) {
            app.packageManager.getComponentEnabledSetting(handedOver) == PackageManager.COMPONENT_ENABLED_STATE_ENABLED
        }

        AppLanguage.pick(page.get(), "ja")
        assertEquals("Android has it", "ja", kept())
        assertEquals("at once", "レイヤー", tr("Layers"))

        // Settings › Apps › ProCraft › Language changes it: the app hears it as a change of its
        // configuration, and the row reads the same
        app.getSystemService(android.app.LocaleManager::class.java).applicationLocales = LocaleList.forLanguageTags("fr")
        updateLanguage(app, app.resources.configuration)
        assertEquals("Calques", tr("Layers"))
        assertEquals(listOf("fr"), pickedLanguage(app))

        AppLanguage.pick(page.get(), null)
        assertEquals("System: none kept", "", kept())
        assertEquals("System: the German system's words", "Ebenen", tr("Layers"))
    }

    @Test
    @Config(sdk = [32])
    fun the_canvas_is_made_again_in_the_language_picked_meanwhile_keeping_the_artwork_open() {
        val canvas = Robolectric.buildActivity(Canvas::class.java).setup()
        val first = canvas.get()
        first.kept.artwork = "/data/artworks/a1"
        assertEquals("Ebenen", first.says)

        // the settings page over it, French picked there, and back
        canvas.pause().stop()
        val page = Robolectric.buildActivity(SettingsPage::class.java).setup()
        AppLanguage.pick(page.get(), "fr")
        // (the page made again in French first, as AppCompat has it)
        idle()
        page.pause().stop().destroy()
        // (a restart starts it too)
        canvas.restart().resume()
        idle()

        val again = canvas.get()
        assertNotSame("made again", first, again)
        assertEquals("in French", "Calques", again.says)
        assertEquals("the artwork open kept", "/data/artworks/a1", again.kept.artwork)

        // back with nothing changed: as it was
        canvas.pause().stop().restart().resume()
        idle()
        assertEquals("not made again", again, canvas.get())
    }

    /** The language kept for the app, as the next run reads it (none: ""). */
    private fun kept(): String = LocaleManagerCompat.getApplicationLocales(app).toLanguageTags()

    private fun idle() = shadowOf(Looper.getMainLooper()).idle()

    /**
     * Waits for [done] (AppCompat keeps the language on a thread of its own), at most 10 seconds;
     * not [required], at most 3 (it may have been done in an earlier test).
     */
    private fun waitUntil(what: String, required: Boolean = true, done: () -> Boolean) {
        val until = System.currentTimeMillis() + if (required) 10_000 else 3_000
        while (!done()) {
            if (System.currentTimeMillis() >= until) {
                check(!required) { "never: $what" }
                return
            }
            idle()
            Thread.sleep(20)
        }
    }

    private companion object {
        /** The core's words for "Layers", by language. */
        val WORDS = mapOf(
            "de" to mapOf("Layers" to "Ebenen"),
            "fr" to mapOf("Layers" to "Calques"),
            "ja" to mapOf("Layers" to "レイヤー"),
        )
    }
}
