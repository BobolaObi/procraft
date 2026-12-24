package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.core.BrushInfo
import io.github.artcraftandroid.procraft.core.CanvasSessionInterface
import java.io.File
import java.lang.reflect.Proxy
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.Timeout

/**
 * Discord: "+" on the brush library's page did nothing in a new library (it has no set to put a
 * brush in, and the page had no way to make one), and in a set it only added a row, the studio
 * never opening on it. "+" is now the tablet's menu: Create new brush (in the set shown, opened in
 * the studio, where Cancel throws it away) and Create new set, then Import from Files; a library
 * with no sets offers a set first, and a brush that can't be made says why.
 */
class PocketLibraryAddTest {
    // a hang fails in a minute rather than holding the run
    @get:Rule
    val timeout: Timeout = Timeout.seconds(60)

    private val dir = "src/main/java/io/github/artcraftandroid/procraftpocket"

    /**
     * A library as the core keeps it: its sets' brushes by name and the brush in use. A new brush
     * goes at the top of its set and is chosen; a new set goes at the top; a brush deleted leaves
     * the one below in use.
     */
    private class Library(vararg sets: List<String>) {
        val sets = sets.map { it.toMutableList() }.toMutableList()
        var current = 0 to 0
        val calls = mutableListOf<String>()
        val session = Proxy.newProxyInstance(CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java)) { _, m, args ->
            // Kotlin's unsigned arguments give the method a suffixed name, and come as Int
            val name = m.name.substringBefore('-')
            val a = args.orEmpty().map { (it as Number).toInt() }
            calls += name + a.joinToString(", ", "(", ")")
            when (name) {
                "newBrush" -> this.sets.getOrNull(a[0])?.let {
                    it.add(0, "Untitled Brush")
                    current = a[0] to 0
                    0u
                }
                "newBrushSet" -> {
                    this.sets.add(0, mutableListOf())
                    current = current.first + 1 to current.second
                    0
                }
                "currentBrush" -> BrushInfo(current.first.toUInt(), current.second.toUInt(), this.sets.getOrNull(current.first)?.getOrNull(current.second) ?: "")
                "deleteBrush" -> this.sets.getOrNull(a[0])?.takeIf { a[1] in it.indices }?.let {
                    it.removeAt(a[1])
                    true
                } ?: false
                else -> null
            }
        } as CanvasSessionInterface
    }

    @Test
    fun thePlusIsTheTabletsMenuAndAnEmptyLibraryOffersASetFirst() {
        val done = mutableListOf<String>()
        val menu = libraryAddMenu(true, { done += "brush" }, { done += "set" }, { done += "file" })
        assertEquals(listOf(listOf("Create new brush", "Create new set"), listOf("Import from Files")), menu.map { s -> s.map { it.label } })
        menu.flatten().forEach { it.act() }
        assertEquals(listOf("brush", "set", "file"), done)
        // two rows, the gap, one row: as tall as the page's "..." menu (159)
        assertEquals(159f, glassMenuHeight(menu.map { it.size }).value, 0.5f)
        // no set to put a brush in: a set first, or brushes from a file
        val empty = libraryAddMenu(false, { done += "brush" }, { done += "set" }, { done += "file" })
        assertEquals(listOf(listOf("Create new set"), listOf("Import from Files")), empty.map { s -> s.map { it.label } })
    }

    @Test
    fun aNewBrushInAStockSetOpensInTheStudioAndCancelTakesItAway() {
        val lib = Library(listOf("Pencil", "Ink"), listOf("Chalk", "Charcoal"))
        val adding = LibraryAdding()
        var opened = 0
        val told = mutableListOf<String>()
        // the second set shown: the brush at its top, chosen, and the studio open on it
        assertTrue(adding.newBrush(lib.session, 1, 2, { told += it }) { opened++ })
        assertEquals(listOf("Untitled Brush", "Chalk", "Charcoal"), lib.sets[1])
        assertEquals(1 to 0, lib.current)
        assertEquals(1, opened)
        assertTrue(adding.studioNew)
        assertEquals(emptyList<String>(), told)
        // Cancel: it goes again
        adding.studioClosed(lib.session, keep = false)
        assertEquals(listOf("Chalk", "Charcoal"), lib.sets[1])
        assertFalse(adding.studioNew)
        // Done keeps it
        assertTrue(adding.newBrush(lib.session, 1, 2, { told += it }) { opened++ })
        adding.studioClosed(lib.session, keep = true)
        assertEquals(listOf("Untitled Brush", "Chalk", "Charcoal"), lib.sets[1])
        // the studio opened on a brush that was there before: Cancel only undoes its edits
        adding.studioClosed(lib.session, keep = false)
        assertEquals(listOf("Untitled Brush", "Chalk", "Charcoal"), lib.sets[1])
        assertEquals(listOf("Pencil", "Ink"), lib.sets[0])
        assertEquals(2, opened)
    }

    @Test
    fun aNewSetIsShownAndItsFirstBrushOpensInTheStudio() {
        val lib = Library(listOf("Pencil"))
        lib.current = 0 to 0
        val adding = LibraryAdding()
        adding.newSet(lib.session)
        assertEquals(listOf(emptyList(), listOf("Pencil")), lib.sets)
        // the page shows the set just made, once; then the brush in use's again
        val asked = adding.takeShown()
        assertEquals(0, asked)
        assertEquals(0, libraryShownSet(asked, lib.current.first, lib.sets.size))
        assertNull(adding.takeShown())
        assertEquals(1, libraryShownSet(null, lib.current.first, lib.sets.size))
        // "+" › Create new brush in the empty set: made, opened in the studio
        var opened = false
        assertTrue(adding.newBrush(lib.session, 0, lib.sets.size, { error("told $it") }) { opened = true })
        assertEquals(listOf(listOf("Untitled Brush"), listOf("Pencil")), lib.sets)
        assertTrue(opened)
        assertEquals(0 to 0, lib.current)
    }

    @Test
    fun aLibraryWithNoSetsSaysWhyNoBrushCanBeMade() {
        val lib = Library()
        val adding = LibraryAdding()
        val told = mutableListOf<String>()
        var opened = false
        assertFalse(adding.newBrush(lib.session, 0, 0, { told += it }) { opened = true })
        assertEquals(listOf("Make a set with +, then brushes in it."), told)
        assertFalse(opened)
        assertFalse(adding.studioNew)
        assertEquals("nothing asked of the core", emptyList<String>(), lib.calls)
        // the brush in use's set lies in another library: the page shows a set of this one
        assertEquals(0, libraryShownSet(null, 7, 0))
        assertEquals(2, libraryShownSet(null, 7, 3))
        // then a set, and a brush in it
        adding.newSet(lib.session)
        assertTrue(adding.newBrush(lib.session, libraryShownSet(adding.takeShown(), 7, lib.sets.size), lib.sets.size, { told += it }) { opened = true })
        assertTrue(opened)
        assertEquals(listOf(listOf("Untitled Brush")), lib.sets)
    }

    @Test
    fun brushesFromAFileJoinOnceNothingHoldsABrushByItsPlace() {
        var held = true
        var looked = 0
        runBlocking {
            val joins = launch {
                untilPlacesFree {
                    looked++
                    held
                }
            }
            delay(350)
            assertTrue(joins.isActive)
            held = false
            looked = 0
            joins.join()
        }
        // free twice: the studio ends a frame after its panel goes
        assertEquals(2, looked)
        val vm = File("$dir/PocketViewModel.kt").readText()
        val before = vm.substringAfter("private fun addPendingBrushes()").substringBefore("s.addBrushesRead(")
        assertTrue(before.contains("untilPlacesFree { session === s && (panel == Panel.Studio || alert != null) }"))
    }

    @Test
    fun thePagesPlusAndTheStudioGoThroughIt() {
        val page = File("$dir/PocketBrushes.kt").readText()
        // no brush made straight from "+", with nothing opened and nothing said
        assertFalse(page.contains("session.newBrush("))
        assertTrue(page.contains("libraryAddMenu("))
        assertTrue(page.contains("newBrush = { vm.newBrush(shown, sets.size) }"))
        assertTrue(page.contains("newSet = { vm.newBrushSet() }"))
        // the studio's Cancel and Done, and its closing any other way
        assertTrue(page.contains("endStudio(session, vm.libraryAdding, keep, name, typedName.value)"))
        assertTrue(page.contains("endStudio(session, vm.libraryAdding, true, name, typedName.value)"))
        assertTrue(File("$dir/PocketLibraryAdd.kt").readText().substringAfter("fun endStudio(").contains("adding.studioClosed(session, keep)"))
        // an empty library says how to fill it, in the full interface's words
        assertTrue(page.contains("tr(\"This library has no brushes yet\")"))
        val vm = File("$dir/PocketViewModel.kt").readText()
        assertTrue(vm.contains("libraryAdding.newBrush(s, set, sets, ::tell)"))
        assertTrue(vm.contains("openStudio()"))
    }
}
