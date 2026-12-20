package io.github.artcraftandroid.procraft.canvas

import io.github.artcraftandroid.procraft.core.PluginPick
import io.github.artcraftandroid.procraft.core.PluginPickFrom
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.InputStream
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PluginFilePicksTest {
    private data class Answer(val ask: PluginFileAsk, val picked: List<String>)

    private val answers = mutableListOf<Answer>()
    private val opened = mutableListOf<PluginFileAsk>()
    private val picks = PluginFilePicks<String> { ask, picked -> answers += Answer(ask, picked) }

    private fun pick(plugin: String, request: ULong, accept: List<String> = emptyList(), many: Boolean = false) =
        PluginFileAsk.Pick(plugin, request, PluginPick(accept, PluginPickFrom.FILES, many, null))

    private fun pickerOpens() {
        picks.opener = { ask -> opened += ask; true }
    }

    @Test
    fun aPluginsAsksReachTheAppsPickersThroughThePlatform() {
        val asked = mutableListOf<PluginFileAsk>()
        val platform = AndroidPluginPlatform(wakeUp = {}, askFolder = { _, _ -> false }, askFile = { asked += it; true })
        val photos = PluginPick(listOf("image/*"), PluginPickFrom.PHOTOS, true, 2048u)
        assertTrue("the picker is shown: the core answers the plugin { request }, not unsupported", platform.pickFile("jane.refs", 7u, photos))
        assertTrue(platform.saveFile("jane.refs", 8u, "/data/set.krf", "Set.krf"))
        assertEquals(listOf(PluginFileAsk.Pick("jane.refs", 7u, photos), PluginFileAsk.Save("jane.refs", 8u, "/data/set.krf", "Set.krf")), asked)
        assertFalse(AndroidPluginPlatform({}, { _, _ -> true }, { false }).pickFile("jane.refs", 9u, photos))
    }

    @Test
    fun theFilesPickedGoBackToTheAskOnce() {
        pickerOpens()
        val ask = pick("jane.refs", 7u, many = true)
        picks.ask(ask)
        assertEquals(listOf<PluginFileAsk>(ask), opened)
        assertTrue(picks.showing)
        assertTrue("nothing told before the picker answers", answers.isEmpty())

        picks.picked(listOf("content://docs/a.png", "content://docs/b.png"))
        assertEquals(listOf(Answer(ask, listOf("content://docs/a.png", "content://docs/b.png"))), answers)
        assertFalse(picks.showing)

        // a second answer (a stray result) reaches no one
        picks.picked(listOf("content://docs/other.png"))
        picks.picked(emptyList())
        assertEquals(1, answers.size)
    }

    @Test
    fun aCancelledPickerAnswersTheAskWithNothing() {
        pickerOpens()
        val ask = PluginFileAsk.Save("jane.refs", 3u, "/data/set.krf", "Set.krf")
        picks.ask(ask)
        picks.picked(emptyList())
        assertEquals(listOf(Answer(ask, emptyList())), answers)
        assertFalse(picks.showing)
    }

    @Test
    fun anAskWhileThePickerShowsIsAnsweredAsCancelledAndTheFirstStillGetsItsFile() {
        pickerOpens()
        val (first, second) = pick("jane.refs", 1u) to pick("sam.notes", 9u)
        picks.ask(first)
        picks.ask(second)
        assertEquals("one picker at a time", 1, opened.size)
        assertEquals(listOf(Answer(second, emptyList())), answers)

        picks.picked(listOf("content://docs/a.png"))
        assertEquals(Answer(first, listOf("content://docs/a.png")), answers.last())
        assertEquals(2, answers.size)

        // and the next ask opens it again
        picks.ask(pick("sam.notes", 10u))
        assertEquals(2, opened.size)
        assertTrue(picks.showing)
    }

    @Test
    fun withNoPickerToShowTheAskIsAnsweredAtOnceAndNothingSticks() {
        // no activity; the picker didn't open; opening it failed outright
        val openers = listOf<((PluginFileAsk) -> Boolean)?>(null, { false }, { throw IllegalStateException("no activity to handle it") })
        for ((i, opener) in openers.withIndex()) {
            picks.opener = opener
            val ask = pick("jane.refs", i.toULong())
            picks.ask(ask)
            assertEquals(Answer(ask, emptyList()), answers.last())
            assertFalse(picks.showing)
        }
        // and a picker that opens later still works
        pickerOpens()
        val ask = pick("jane.refs", 4u)
        picks.ask(ask)
        picks.picked(listOf("content://docs/b.png"))
        assertEquals(Answer(ask, listOf("content://docs/b.png")), answers.last())
        assertEquals(4, answers.size)
    }

    @Test
    fun thePickerTakesThePluginsMimeTypesAndOtherwiseAnyFile() {
        fun types(vararg accept: String) = PluginFilePicks.types(accept.toList()).toList()
        assertEquals(listOf("*/*"), types())
        assertEquals(listOf("image/png", "image/jpeg"), types("image/png", "image/jpeg"))
        assertEquals("cleaned and once each", listOf("image/png", "image/*"), types(" Image/PNG ", "image/png", "image/*"))
        assertEquals(listOf("application/vnd.api+json"), types("application/vnd.api+json"))
        assertEquals("only names it can't take: any file", listOf("*/*"), types("png", "", "image/", "/png", "image/png;q=1"))
        assertEquals("the ones it can take kept", listOf("text/plain"), types("txt", "text/plain"))
        assertEquals("any among them: any", listOf("*/*"), types("image/png", "*/*"))
        assertEquals("an extension the picker knows no type of: any", listOf("*/*"), types("image/png", ".krf"))
    }

    @Test
    fun aPickedFileIsCopiedWholeUpToTheMostAPluginIsHanded() {
        fun copied(from: InputStream, most: Long): ByteArray? = ByteArrayOutputStream().let { out -> if (PluginFileHands.copyUpTo(from, out, most)) out.toByteArray() else null }
        val bytes = ByteArray(200_000) { (it % 251).toByte() }
        assertArrayEquals(bytes, copied(ByteArrayInputStream(bytes), 200_000))
        assertArrayEquals(bytes, copied(Trickle(bytes), 200_000))
        assertEquals("one byte over", null, copied(ByteArrayInputStream(bytes), 199_999))
        assertArrayEquals(ByteArray(0), copied(ByteArrayInputStream(ByteArray(0)), 10))
        // what the core takes (plugins/v2.rs, MOST_PICKED_BYTES)
        assertEquals(1L shl 30, PluginFileHands.MOST_BYTES)
    }

    @Test
    fun aPickedFileIsToldByTheNameItsProviderShows() {
        assertEquals("my photo.png", PluginFilePicks.shownName("my photo.png"))
        assertEquals("photo.png", PluginFilePicks.shownName("  photo.png "))
        assertEquals("file", PluginFilePicks.shownName(null))
        assertEquals("file", PluginFilePicks.shownName("   "))
        assertEquals("file", PluginFilePicks.shownName("a\u0000b.png"))
    }

    /** A stream that gives a few bytes a read, as a slow provider does. */
    private class Trickle(private val bytes: ByteArray) : InputStream() {
        private var at = 0
        override fun read(): Int = if (at < bytes.size) bytes[at++].toInt() and 0xff else -1
        override fun read(b: ByteArray, off: Int, len: Int): Int {
            if (at >= bytes.size) return -1
            val n = minOf(len, 7, bytes.size - at)
            System.arraycopy(bytes, at, b, off, n)
            at += n
            return n
        }
    }
}
