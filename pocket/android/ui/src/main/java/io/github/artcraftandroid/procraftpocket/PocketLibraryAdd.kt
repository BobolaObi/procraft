package io.github.artcraftandroid.procraftpocket

import io.github.artcraftandroid.procraft.core.CanvasSessionInterface
import io.github.artcraftandroid.procraft.tr
import io.github.artcraftandroid.procraft.ui.PcIcons
import kotlinx.coroutines.delay

/**
 * The library page's "+" menu (glass, from its round button), as the tablet's library "+" has it:
 * Create new brush and Create new set, a gap, then Import from Files. A library with no sets yet
 * has nowhere to put a brush, so it offers a set first.
 */
fun libraryAddMenu(hasSets: Boolean, newBrush: () -> Unit, newSet: () -> Unit, import: () -> Unit): List<List<MenuItem>> = listOf(
    listOfNotNull(
        MenuItem(tr("Create new brush"), PcIcons.MenuNewBrush, act = newBrush).takeIf { hasSets },
        MenuItem(tr("Create new set"), PcIcons.MenuNewSet, act = newSet),
    ),
    listOf(MenuItem(tr("Import from Files"), PcIcons.MenuFolder, act = import)),
)

/** The set the library page shows: the one [asked] for (a set just made), else the brush in use's [current], kept among the [sets]. */
fun libraryShownSet(asked: Int?, current: Int, sets: Int): Int = (asked ?: current).coerceIn(0, (sets - 1).coerceAtLeast(0))

/**
 * What the library page's "+" makes. A new brush goes at the top of the set shown, is chosen and
 * opens in the brush studio, where Cancel throws it away again and Done keeps it, as the tablet's
 * does; a new set goes at the top of the library and is shown. A brush that can't be made says why.
 */
class LibraryAdding {
    /** The studio is open on a brush just made: Cancel throws it away. */
    var studioNew = false
        private set

    /** A set just made, for the library page to show once it reads the library again. */
    private var shownNext: Int? = null

    /**
     * A new brush at the top of set [set] of the [sets] in [session]'s library, chosen, then [open]
     * (the studio on it). False, with [tell] saying why, if there is no such set to put it in.
     */
    fun newBrush(session: CanvasSessionInterface, set: Int, sets: Int, tell: (String) -> Unit, open: () -> Unit): Boolean {
        if (set !in 0 until sets || session.newBrush(set.toUInt()) == null) {
            tell(tr("Make a set with +, then brushes in it."))
            return false
        }
        studioNew = true
        open()
        return true
    }

    /** A new empty set at the top of [session]'s library, shown next. */
    fun newSet(session: CanvasSessionInterface) {
        shownNext = session.newBrushSet().toInt()
    }

    /** The set asked to be shown, once: none after. */
    fun takeShown(): Int? = shownNext.also { shownNext = null }

    /** The studio closed, [keep] (Done) or not (Cancel): a brush just made and cancelled goes again. */
    fun studioClosed(session: CanvasSessionInterface, keep: Boolean) {
        if (studioNew && !keep) session.currentBrush().let { session.deleteBrush(it.set, it.index) }
        studioNew = false
    }
}

/**
 * Waits while something holds a brush by its place in the library ([held]: the brush studio, a question about deleting one).
 * Brushes read from a file go in above the others and move them: joined with the studio open, its Cancel put the brush back
 * in its old place, over another set's brush. Free twice in a row: the studio ends a frame after its panel goes.
 */
suspend fun untilPlacesFree(held: () -> Boolean) {
    var free = 0
    while (true) {
        free = if (held()) 0 else free + 1
        if (free == 2) return
        delay(PLACES_FREE_MS)
    }
}

/** How often [untilPlacesFree] looks. */
private const val PLACES_FREE_MS = 100L

/** The studio on [session]'s brush ends, its settings and the name [typed] over [name] kept ([keep], Done) or not (Cancel). */
fun endStudio(session: CanvasSessionInterface, adding: LibraryAdding, keep: Boolean, name: String, typed: String) {
    session.studioEnd(keep)
    val renamed = typed.trim()
    if (keep && renamed.isNotEmpty() && renamed != name.trim()) {
        val b = session.currentBrush()
        session.renameBrush(b.set, b.index, renamed)
    }
    // a brush just made and cancelled goes again
    adding.studioClosed(session, keep)
}
