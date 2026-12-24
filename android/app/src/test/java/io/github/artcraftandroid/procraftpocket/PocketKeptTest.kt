package io.github.artcraftandroid.procraftpocket

import android.app.Application
import android.content.ComponentCallbacks2
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.click
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.BrushInfo
import io.github.artcraftandroid.procraft.core.CanvasSessionInterface
import io.github.artcraftandroid.procraft.core.InternalException
import io.github.artcraftandroid.procraft.trimSession
import io.github.artcraftandroid.procraft.ui.ActivityKnown
import java.io.File
import java.lang.reflect.InvocationHandler
import java.lang.reflect.Proxy
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.async
import kotlinx.coroutines.job
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * What Pocket lost where the full interface didn't: brushes made or changed since the canvas opened (written only on
 * going back to the gallery, so gone if the system ended the app meanwhile), the undo steps before a layer's opacity
 * was dragged (each move was a step), and the app itself at a touch that failed.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class PocketKeptTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    /** What the session was asked, each call by its name (unsigned arguments give the method a suffix) and arguments. */
    private val calls = java.util.Collections.synchronizedList(mutableListOf<String>())

    private fun session(answer: (String) -> Any? = { null }): CanvasSessionInterface {
        val said = InvocationHandler { _, m, args ->
            val name = m.name.substringBefore('-')
            calls += name + args.orEmpty().joinToString(", ", "(", ")")
            answer(name)
        }
        return Proxy.newProxyInstance(CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java), said) as CanvasSessionInterface
    }

    @Test
    fun aRunOfBrushChangesIsKeptWithoutLeavingTheCanvas() {
        val io = java.util.concurrent.Executors.newSingleThreadExecutor()
        val held = java.util.concurrent.CountDownLatch(1)
        io.execute { held.await() }
        val s = session { true }
        var told = 0
        runBlocking {
            val keep = PocketKeepBrushes("brushes", CoroutineScope(coroutineContext), io.asCoroutineDispatcher()) { told++ }
            repeat(5) { keep.changed(s) }
            repeat(5) { keep.chosen(s) }
            held.countDown()
            coroutineContext.job.children.forEach { it.join() }
            // a change after a write is written too
            keep.changed(s)
        }
        io.shutdown()
        assertEquals(listOf("keepBrushChoices(brushes)", "keepBrushes(brushes)", "keepBrushes(brushes)"), calls.sorted())
        assertEquals(0, told)
    }

    @Test
    fun anArtworkOpenedMeanwhileReadsTheLibraryOnceItIsKept() {
        val writing = java.util.concurrent.CountDownLatch(1)
        val held = java.util.concurrent.CountDownLatch(1)
        val s = session {
            writing.countDown()
            held.await()
            true
        }
        runBlocking(kotlinx.coroutines.Dispatchers.Default) {
            val keep = PocketKeepBrushes("brushes", this) {}
            keep.changed(s)
            writing.await()
            val read = async { keep.reading { calls.add("read") } }
            kotlinx.coroutines.delay(100)
            assertFalse(read.isCompleted)
            held.countDown()
            read.await()
        }
        assertEquals(listOf("keepBrushes(brushes)", "read"), calls)
    }

    @Test
    fun aLibraryThatCantBeKeptIsToldOnceUntilItIs() {
        var works = false
        val s = session { works }
        var told = 0
        runBlocking {
            val keep = PocketKeepBrushes("brushes", this) { told++ }
            keep.now(s)
            keep.now(s)
            assertEquals(1, told)
            works = true
            keep.now(s)
            works = false
            keep.now(s)
        }
        assertEquals(2, told)
    }

    /** Every place the interface changes the library says so to what keeps it; so does the app going away. */
    @Test
    fun whatChangesTheLibraryKeepsIt() {
        val dir = File("../../pocket/android/ui/src/main/java/io/github/artcraftandroid/procraftpocket")
        val changes = Regex("""session\.(newBrushLibrary|openBrushLibraryById|renameBrushLibraryById|duplicateBrushById|deleteBrushById)\(""")
        val lines = File(dir, "PocketBrushes.kt").readLines()
        val at = lines.indices.filter { changes.containsMatchIn(lines[it]) }
        assertEquals(5, at.size)
        for (i in at) assertTrue(lines[i], "vm.libraryChanged()" in lines[i] + lines[i + 1])
        val model = File(dir, "PocketViewModel.kt").readText()
        assertTrue("if (!front) keepBrushes.changed(s)" in model.substringAfter("fun appInFront("))
        // and an artwork opening reads it in its turn
        val reads = model.lines().filter { ".openBrushes(" in it }
        assertTrue("$reads", reads.isNotEmpty() && reads.all { "keepBrushes.reading {" in it })
    }

    /** Both interfaces tell of a library or palettes that couldn't be read, once the canvas shows. */
    @Test
    fun brushesAndPalettesThatCouldntBeReadAreToldOf() {
        val pocket = File("../../pocket/android/ui/src/main/java/io/github/artcraftandroid/procraftpocket/PocketViewModel.kt").readText()
        val shown = pocket.substringAfter("screen = PocketScreen.Canvas(made.second)").substringBefore("keepSaved(made.first")
        assertTrue("made.first.takeBrushesUnread(), palettes.takeUnread()" in shown)
        val full = File("src/main/java/io/github/artcraftandroid/procraft/canvas/CanvasViewModel.kt").readText()
        val start = full.substringAfter("private fun start(s: CanvasSession").substringBefore("fun select(tool: ToolKind)")
        assertTrue("s.takeBrushesUnread(), paletteStore.takeUnread()" in start.substringAfter("screen = Screen.CANVAS"))
    }

    @Test
    fun aNameTypedInTheStudioIsKeptAsItCloses() {
        val s = session { if (it == "currentBrush") BrushInfo(1u, 2u, "Ink", 7uL) else if (it == "renameBrushById" || it == "deleteBrushById") true else null }
        endStudio(s, LibraryAdding(), true, "Ink", " Wet Ink ")
        assertTrue("$calls", calls.contains("renameBrushById(7, Wet Ink)"))
        calls.clear()
        endStudio(s, LibraryAdding(), false, "Ink", "Wet Ink")
        assertEquals(listOf("studioEnd(false)"), calls)
    }

    @Test
    fun anOpacityDragIsOneStepHoweverManyMoves() {
        val s = session { true }
        compose.setContent {
            var v by remember { mutableFloatStateOf(1f) }
            val drag = remember { OpacityDrag(s, 7uL) }
            Box(Modifier.size(200.dp, 80.dp).testTag("row")) {
                SliderRow("Opacity", v, width = 200.dp, onLet = { drag.letGo() }) {
                    v = it
                    drag.moved(it)
                }
            }
        }
        val track = Offset(0f, 0f)
        compose.onNodeWithTag("row").performTouchInput {
            // the track lies under the name's row: found by where a tap changes the value
            down(track + Offset(150f, 42f))
            repeat(20) { moveBy(Offset(-5f, 0f)) }
            up()
        }
        compose.waitForIdle()
        fun done() = calls.count { it.startsWith("setLayerOpacity") && it.endsWith("true)") }
        assertTrue("${calls.size} moves", calls.size > 10)
        assertEquals("$calls", 1, done())
        assertTrue(calls.last().endsWith("true)"))
        calls.clear()
        compose.onNodeWithTag("row").performTouchInput { click(track + Offset(60f, 42f)) }
        compose.waitForIdle()
        assertEquals("$calls", 1, done())
    }

    @Test
    fun aTouchThatFailsLetsItsTouchesGoAndTheAppGoesOn() {
        val s = session()
        guardTouch(s) { throw InternalException("min > max") }
        assertEquals(listOf("touchCancel()"), calls)
        calls.clear()
        // (and the letting go failing too)
        guardTouch(session { throw IllegalStateException("closed") }) { throw InternalException("min > max") }
        assertEquals(listOf("touchCancel()"), calls)
    }

    @Test
    fun theCanvasIsTrimmedAsTheAppGoesOutOfSightOrMemoryRunsShort() {
        val s = session()
        @Suppress("DEPRECATION")
        assertFalse(trimSession(ComponentCallbacks2.TRIM_MEMORY_RUNNING_MODERATE, s))
        assertTrue(calls.isEmpty())
        assertTrue(trimSession(ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN, s))
        assertTrue(trimSession(ComponentCallbacks2.TRIM_MEMORY_BACKGROUND, null))
        assertEquals(listOf("trimMemory()"), calls)
    }

    /** Both interfaces start the GPU's record before their model is made, and trim the canvas (only the activities can do either). */
    @Test
    fun bothInterfacesStartAndTrimAlike() {
        for (name in listOf("MainActivity", "PocketActivity")) {
            val text = File("src/main/java/io/github/artcraftandroid/procraft/$name.kt").readText()
            val create = text.substringAfter("override fun onCreate(")
            val begin = create.indexOf("AppStart.begin(this)")
            assertTrue(name, begin > create.indexOf("AppLog.start(this)") && begin < create.indexOf("val model = vm"))
            assertTrue(name, "AppStart.trim(this, level, vm.session)" in text.substringAfter("override fun onTrimMemory("))
        }
    }
}
