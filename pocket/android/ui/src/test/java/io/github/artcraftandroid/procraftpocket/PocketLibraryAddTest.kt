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
     * A library as the core keeps it: its sets' brushes by name and the brush in use, each set and
     * brush with a number of its own. A new brush goes at the top of its set and is chosen; a new
     * set goes at the top; a brush deleted leaves the one below in use.
     */
    private class Library(vararg sets: List<String>) {
        private class Brush(val id: Int, val name: String)
        private class Set(val id: Int, val brushes: MutableList<Brush>)

        private var numbers = 0
        private val held = sets.map { set -> Set(++numbers, set.map { Brush(++numbers, it) }.toMutableList()) }.toMutableList()
        val sets get() = held.map { set -> set.brushes.map { it.name } }
        var current = 0 to 0

        /** Set [i]'s number, none if there is no such set. */
        fun set(i: Int): ULong? = held.getOrNull(i)?.id?.toULong()
        val calls = mutableListOf<String>()
        val session = Proxy.newProxyInstance(CanvasSessionInterface::class.java.classLoader, arrayOf(CanvasSessionInterface::class.java)) { _, m, args ->
            // Kotlin's unsigned arguments give the method a suffixed name, and come as Int
            val name = m.name.substringBefore('-')
            val a = args.orEmpty().map { (it as Number).toInt() }
            calls += name + a.joinToString(", ", "(", ")")
            when (name) {
                "newBrushById" -> held.withIndex().firstOrNull { it.value.id == a[0] }?.let { (i, set) ->
                    set.brushes.add(0, Brush(++numbers, "Untitled Brush"))
                    current = i to 0
                    numbers.toULong()
                }
                "newBrushSet" -> {
                    held.add(0, Set(++numbers, mutableListOf()))
                    current = current.first + 1 to current.second
                    0
                }
                "currentBrush" -> held.getOrNull(current.first)?.brushes?.getOrNull(current.second).let {
                    BrushInfo(current.first.toUInt(), current.second.toUInt(), it?.name ?: "", it?.id?.toULong() ?: 0uL)
                }
                "deleteBrushById" -> held.any { set -> set.brushes.removeAll { it.id == a[0] } }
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
        assertTrue(adding.newBrush(lib.session, lib.set(1), { told += it }) { opened++ })
        assertEquals(listOf("Untitled Brush", "Chalk", "Charcoal"), lib.sets[1])
        assertEquals(1 to 0, lib.current)
        assertEquals(1, opened)
        assertTrue(adding.studioNew != null)
        assertEquals(emptyList<String>(), told)
        // Cancel: it goes again
        adding.studioClosed(lib.session, keep = false)
        assertEquals(listOf("Chalk", "Charcoal"), lib.sets[1])
        assertNull(adding.studioNew)
        // Done keeps it
        assertTrue(adding.newBrush(lib.session, lib.set(1), { told += it }) { opened++ })
        adding.studioClosed(lib.session, keep = true)
        assertEquals(listOf("Untitled Brush", "Chalk", "Charcoal"), lib.sets[1])
        // the studio opened on a brush that was there before: Cancel only undoes its edits
        adding.studioClosed(lib.session, keep = false)
        assertEquals(listOf("Untitled Brush", "Chalk", "Charcoal"), lib.sets[1])
        assertEquals(listOf("Pencil", "Ink"), lib.sets[0])
        assertEquals(2, opened)
        // another brush in use by the time the studio is cancelled: the one just made goes, not that
        assertTrue(adding.newBrush(lib.session, lib.set(1), { told += it }) { opened++ })
        lib.current = 0 to 1
        adding.studioClosed(lib.session, keep = false)
        assertEquals(listOf(listOf("Pencil", "Ink"), listOf("Untitled Brush", "Chalk", "Charcoal")), lib.sets)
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
        assertTrue(adding.newBrush(lib.session, lib.set(0), { error("told $it") }) { opened = true })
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
        assertFalse(adding.newBrush(lib.session, null, { told += it }) { opened = true })
        assertEquals(listOf("Make a set with +, then brushes in it."), told)
        assertFalse(opened)
        assertNull(adding.studioNew)
        assertEquals("nothing asked of the core", emptyList<String>(), lib.calls)
        // the brush in use's set lies in another library: the page shows a set of this one
        assertEquals(0, libraryShownSet(null, 7, 0))
        assertEquals(2, libraryShownSet(null, 7, 3))
        // then a set, and a brush in it
        adding.newSet(lib.session)
        assertTrue(adding.newBrush(lib.session, lib.set(libraryShownSet(adding.takeShown(), 7, lib.sets.size)), { told += it }) { opened = true })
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
        assertTrue(page.contains("newBrush = { vm.newBrush(sets.getOrNull(shown)?.id) }"))
        assertTrue(page.contains("newSet = { vm.newBrushSet() }"))
        // the studio's Cancel and Done, and its closing any other way
        assertTrue(page.contains("endStudio(session, vm.libraryAdding, keep, name, typedName.value)"))
        assertTrue(page.contains("endStudio(session, vm.libraryAdding, true, name, typedName.value)"))
        assertTrue(File("$dir/PocketLibraryAdd.kt").readText().substringAfter("fun endStudio(").contains("adding.studioClosed(session, keep)"))
        // an empty library says how to fill it, in the full interface's words
        assertTrue(page.contains("tr(\"This library has no brushes yet\")"))
        val vm = File("$dir/PocketViewModel.kt").readText()
        assertTrue(vm.contains("libraryAdding.newBrush(s, set, ::tell)"))
        assertTrue(vm.contains("openStudio()"))
    }
}
