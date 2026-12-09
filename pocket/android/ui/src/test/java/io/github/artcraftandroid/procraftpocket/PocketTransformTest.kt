package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.geometry.Offset
import io.github.artcraftandroid.procraft.core.TransformBox
import io.github.artcraftandroid.procraft.core.TransformHandle
import io.github.artcraftandroid.procraft.core.TransformKind
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Transform's box over the canvas: where its nodes land through the view, and how many each kind shows. */
class PocketTransformTest {
    private fun box(corners: List<Float>, mesh: List<Float> = emptyList()) =
        TransformBox(corners = corners, canUndo = false, mesh = mesh, grid = emptyList(), width = 0f, height = 0f, angle = 0f, snapLines = emptyList())

    /** A 100 × 50 box from the canvas's top left. */
    private val corners = listOf(0f, 0f, 100f, 0f, 100f, 50f, 0f, 50f)

    /** A warp's 16 control points spread evenly over that box, row by row. */
    private val mesh = (0 until 16).flatMap { i -> listOf((i % 4) * 100f / 3f, (i / 4) * 50f / 3f) }

    private val still = listOf(1f, 0f, 0f, 1f, 0f, 0f)
    private val warpCorners = listOf(0, 3, 12, 15)

    private fun near(what: String, want: Offset, got: Offset) {
        assertEquals("$what x", want.x, got.x, 0.001f)
        assertEquals("$what y", want.y, got.y, 0.001f)
    }

    @Test
    fun theCornersLandWhereTheViewPutsThem() {
        // zoomed to 200% and moved 10 right, 20 down
        val m = listOf(2f, 0f, 0f, 2f, 10f, 20f)
        val shown = boxNodes(TransformKind.FREEFORM, box(corners), m, warpCorners)!!
        val want = listOf(Offset(10f, 20f), Offset(210f, 20f), Offset(210f, 120f), Offset(10f, 120f))
        want.forEachIndexed { i, p -> near("corner $i", p, shown.corners[i]) }
        // the nodes: the corners, then the middles of the edges (top, right, bottom, left)
        val nodes = want + listOf(Offset(110f, 20f), Offset(210f, 70f), Offset(110f, 120f), Offset(10f, 70f))
        nodes.forEachIndexed { i, p -> near("node $i", p, shown.nodes[i].second) }
        assertEquals(
            (0..3).map { TransformHandle.Corner(it.toUByte()) } + (0..3).map { TransformHandle.Edge(it.toUByte()) },
            shown.nodes.map { it.first },
        )
    }

    @Test
    fun aTurnedViewTurnsTheBox() {
        // a quarter turn clockwise: canvas (x, y) shows at (300 - y, x)
        val m = listOf(0f, 1f, -1f, 0f, 300f, 0f)
        near("a point", Offset(250f, 100f), canvasToWindow(100f, 50f, m))
        val shown = boxNodes(TransformKind.UNIFORM, box(corners), m, warpCorners)!!
        near("top left", Offset(300f, 0f), shown.corners[0])
        near("top right", Offset(300f, 100f), shown.corners[1])
        near("bottom right", Offset(250f, 100f), shown.corners[2])
        near("bottom left", Offset(250f, 0f), shown.corners[3])
        near("top edge", Offset(300f, 50f), shown.nodes[4].second)
    }

    @Test
    fun eachKindShowsItsNodes() {
        // the box's three kinds: four corners and four edges, whatever the mesh
        for (kind in listOf(TransformKind.FREEFORM, TransformKind.UNIFORM, TransformKind.DISTORT)) {
            val shown = boxNodes(kind, box(corners, mesh), still, warpCorners)!!
            assertEquals("$kind nodes", 8, shown.nodes.size)
            assertFalse("$kind is no warp", shown.warp)
        }
        // a warp: its control points shown, where the mesh has them (the corners, or all 16)
        val warp = boxNodes(TransformKind.WARP, box(corners, mesh), still, warpCorners)!!
        assertTrue(warp.warp)
        assertEquals(4, warp.nodes.size)
        assertEquals(warpCorners.map { TransformHandle.Mesh(it.toUByte()) }, warp.nodes.map { it.first })
        near("warp top right", Offset(100f, 0f), warp.nodes[1].second)
        near("warp bottom right", Offset(100f, 50f), warp.nodes[3].second)
        assertEquals(16, boxNodes(TransformKind.WARP, box(corners, mesh), still, (0 until 16).toList())!!.nodes.size)
        // a point past the 16 is none
        assertEquals(4, boxNodes(TransformKind.WARP, box(corners, mesh), still, warpCorners + 16)!!.nodes.size)
        // a warp not given its mesh yet shows the box
        val bare = boxNodes(TransformKind.WARP, box(corners), still, warpCorners)!!
        assertFalse(bare.warp)
        assertEquals(8, bare.nodes.size)
    }

    @Test
    fun theBoxIsDrawnInTheTabletsColours() {
        val tablet = File("../../../android/app/src/main/java/io/github/artcraftandroid/procraft/ui/TransformUi.kt").readText()
        val pocket = File("src/main/java/io/github/artcraftandroid/procraftpocket/PocketTransform.kt").readText()
        for (name in listOf("NodeBlue", "RotateGreen", "RotateLine", "TurnOrange", "TurnLine", "Dash", "DashGap", "NodeShadow", "MeshLine")) {
            val colour = Regex("""\b$name = Color\((0x[0-9A-Fa-f]{8})\)""")
            val want = colour.find(tablet)?.groupValues?.get(1)
            assertNotNull("the tablet's $name", want)
            assertEquals(name, want, colour.find(pocket)?.groupValues?.get(1))
        }
    }

    @Test
    fun noBoxWithoutAWholeViewOrBox() {
        assertNull(boxNodes(TransformKind.FREEFORM, box(corners), listOf(1f, 0f, 0f, 1f), warpCorners))
        assertNull(boxNodes(TransformKind.FREEFORM, box(listOf(0f, 0f, 100f, 0f)), still, warpCorners))
    }
}
