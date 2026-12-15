package io.github.artcraftandroid.procraft.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Discord (a phone in Arabic, the Full interface): labels broke a letter or two off their words (the
 * brush sets' names, the adjustment's name, Liquify's buttons), and the Gallery button was cut to
 * most of its word.
 */
class NarrowLabelsTest {
    private fun source(path: String) = File("src/main/java/io/github/artcraftandroid/procraft/$path").readText()

    @Test
    fun theFacesTrackingIsLeftOutOfScriptsItWasNotMeasuredIn() {
        // Latin, Cyrillic and Greek take it, as measured
        for (tag in listOf("en", "en-US", "de", "fr-CA", "pt-BR", "ru", "uk", "pl", "tr", "vi", "sw", "fil", "id", "ms", "el", "sr-Latn", "sr-Cyrl-RS")) {
            assertTrue(tag, takesTracking(tag))
        }
        // Arabic (its letters joined: Android lays them out without it but measures them with it, so a
        // word sized to itself came out too narrow and wrapped its last letter), the Indian scripts, Thai
        // and the Han, kana and Hangul scripts are drawn as their fonts set them
        for (tag in listOf("ar", "ar-EG", "ur", "fa", "hi", "mr", "bn", "pa", "pa-Guru", "ta", "te", "th", "ja", "ko", "zh-Hans", "zh-Hant", "uz-Arab")) {
            assertFalse(tag, takesTracking(tag))
        }
        // an empty or unknown tag keeps it
        assertTrue(takesTracking(""))
        assertTrue(takesTracking("und"))
        // the theme asks it of the interface's language
        assertTrue(source("ui/Type.kt").contains("letterSpacing = if (tracked) TRACKING.em else 0.em"))
    }

    @Test
    fun aSetsNameTakesItsCellsWholeWidthAndGalleryFitsItsButton() {
        val library = source("ui/BrushLibrary.kt")
        // the name beside the icon gets all the room there, not only what it measured (a hair short)
        assertTrue(library.contains("val nameModifier = Modifier.weight(1f).padding(start = 1.dp, end = 8.dp)"))
        assertTrue(library.contains("modifier = Modifier.weight(1f).padding(start = 1.dp, end = 8.dp),"))
        // Gallery drawn smaller to fit its button in a language whose word is long, never cut
        val chrome = source("ui/Chrome.kt").substringAfter("private fun ActionButtons(").substringBefore("ActionButton(")
        assertTrue(chrome.contains("autoSize = TextAutoSize.StepBased(minFontSize = GalleryLeast, maxFontSize = 18.sp"))
        assertFalse(chrome.contains("softWrap = false"))
        assertEquals(11f, GalleryLeast.value, 0f)
    }
}
