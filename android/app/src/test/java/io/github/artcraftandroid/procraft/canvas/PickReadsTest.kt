package io.github.artcraftandroid.procraft.canvas

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test

/** The eyedropper while its reads are slow: each ends only when the test says so. */
class PickReadsTest {
    private data class Seen(val x: Float, val rgb: Int?)

    private val reading = mutableListOf<Pair<Float, CompletableDeferred<Int?>>>()
    private var shown: Seen? = null
    private val everShown = mutableListOf<Seen?>()
    private val taken = mutableListOf<Int?>()
    private val reads = PickReads<Seen, Int>(
        CoroutineScope(Dispatchers.Unconfined + Job()),
        read = { x, _ -> CompletableDeferred<Int?>().also { reading += x to it }.await() },
        landed = { now, rgb -> now.copy(rgb = rgb) },
        show = { shown = it; everShown += it },
    )

    private fun move(x: Float) = reads.move(x, 0f) { Seen(x, it?.rgb) }

    private fun letGo() = reads.letGo { taken += it.rgb }

    /** The [i]th read ends with [rgb]. */
    private fun ends(i: Int, rgb: Int?) = reading[i].second.complete(rgb)

    @Test
    fun aReadsEndLeavesItWhereTheFingerIs() {
        move(1f)
        assertEquals(Seen(1f, null), shown)
        move(2f)
        move(3f)
        assertEquals("at once under the finger, the read still going", Seen(3f, null), shown)
        ends(0, 10)
        assertEquals("the first point's colour, not its place", Seen(3f, 10), shown)
        // the newest point is read next, those between are not
        assertEquals(listOf(1f, 3f), reading.map { it.first })
        move(4f)
        ends(1, 30)
        assertEquals(Seen(4f, 30), shown)
        ends(2, null)
        assertEquals("nothing there: the colour stays", Seen(4f, 30), shown)
        assertEquals("never back", everShown.map { it!!.x }, everShown.map { it!!.x }.sorted())
    }

    @Test
    fun letGoItTakesTheLastPointsColour() {
        move(1f)
        move(2f)
        letGo()
        assertEquals(emptyList<Int?>(), taken)
        ends(0, 10)
        assertEquals("the first point's isn't it", emptyList<Int?>(), taken)
        ends(1, 20)
        assertEquals(listOf<Int?>(20), taken)
        assertEquals(null, shown)
        assertFalse("none held", letGo())
    }

    @Test
    fun aLateReadBringsNoCancelledPickBack() {
        move(1f)
        move(2f)
        reads.cancel()
        assertEquals(null, shown)
        ends(0, 10)
        assertEquals(null, shown)
        assertEquals("nor is it read further", 1, reading.size)
        // nor let go and then cancelled
        move(5f)
        letGo()
        reads.cancel()
        ends(1, 50)
        assertEquals(null, shown)
        assertEquals(emptyList<Int?>(), taken)
    }

    @Test
    fun aLateReadSaysNothingInTheNextPick() {
        // cancelled, and the next opened before its read ends
        move(1f)
        reads.cancel()
        move(7f)
        ends(0, 10)
        assertEquals(Seen(7f, null), shown)
        ends(1, 70)
        assertEquals(Seen(7f, 70), shown)
        // let go, and the next opened: the first's colour is taken, the next stays as it is
        move(8f)
        letGo()
        move(9f)
        assertEquals(Seen(9f, null), shown)
        ends(2, 80)
        assertEquals(listOf<Int?>(80), taken)
        assertEquals(Seen(9f, null), shown)
        ends(3, 90)
        assertEquals(Seen(9f, 90), shown)
        // and the Reference window's shown in its place isn't written over
        move(10f)
        letGo()
        reads.giveWay()
        shown = Seen(100f, 1)
        ends(4, 100)
        assertEquals(Seen(100f, 1), shown)
        assertEquals(listOf<Int?>(80, 100), taken)
    }
}
