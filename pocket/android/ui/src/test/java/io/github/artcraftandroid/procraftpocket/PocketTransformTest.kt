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
        for (name in listOf("RotateGreen", "RotateLine", "TurnOrange", "TurnLine", "MeshLine")) {
            val colour = Regex("""\b$name = Color\((0x[0-9A-Fa-f]{8})\)""")
            val want = colour.find(tablet)?.groupValues?.get(1)
            assertNotNull("the tablet's $name", want)
            assertEquals(name, want, colour.find(pocket)?.groupValues?.get(1))
        }
        // its nodes and dashes are the tablet's own drawing (SelectionMarks.kt)
        for (name in listOf("Dash", "DashGap", "NodeBlue", "node", "nodeShadow")) assertTrue(name, pocket.contains("import io.github.artcraftandroid.procraft.ui.$name\n"))
    }

    @Test
    fun noBoxWithoutAWholeViewOrBox() {
        assertNull(boxNodes(TransformKind.FREEFORM, box(corners), listOf(1f, 0f, 0f, 1f), warpCorners))
        assertNull(boxNodes(TransformKind.FREEFORM, box(listOf(0f, 0f, 100f, 0f)), still, warpCorners))
    }

    @Test
    fun warpsAdvancedMeshTakesSnappingsPlaceAndTethersItsPointsAsMeasured() {
        // pulled up, the six buttons; a warp has the Advanced Mesh where the others have Snapping
        assertEquals(listOf("Snapping", "Flip Horizontal", "Flip Vertical", "Rotate 45°", "Fit to Canvas", "Reset"), transformToolNames(false))
        assertEquals("Advanced Mesh", transformToolNames(true)[0])
        assertEquals(transformToolNames(false).drop(1), transformToolNames(true).drop(1))
        // the tethers: 1 wide, a 1-long dot every 3 (canvas-chrome, Warp: "1 pt dots every 3 pt")
        assertEquals(1f, MeshTetherSize.Width.value, 0f)
        assertEquals(1f, MeshTetherSize.Dot.value, 0f)
        assertEquals(3f, MeshTetherSize.Every.value, 0f)
        // along the four rows (3 each) and down the two sides (3 each), each pair once
        assertEquals(18, MESH_TETHERS.size)
        assertEquals(18, MESH_TETHERS.map { (a, b) -> minOf(a, b) to maxOf(a, b) }.toSet().size)
        val rows = MESH_TETHERS.filter { (a, b) -> a / 4 == b / 4 }
        assertEquals(12, rows.size)
        assertTrue(rows.all { (a, b) -> b == a + 1 })
        val sides = MESH_TETHERS - rows.toSet()
        assertTrue(sides.all { (a, b) -> b == a + 4 && a % 4 in listOf(0, 3) })
        // the inner points are tethered along their rows only: each has its two row neighbours
        for (inner in listOf(5, 6, 9, 10)) assertEquals("$inner", 2, MESH_TETHERS.count { inner in it.toList() })
        // through the view: the first runs from the top left a third of the way along the top
        val zoomed = listOf(2f, 0f, 0f, 2f, 10f, 20f)
        val tethers = meshTethers(mesh, zoomed)
        assertEquals(18, tethers.size)
        near("first from", Offset(10f, 20f), tethers[0].first)
        near("first to", Offset(10f + 200f / 3f, 20f), tethers[0].second)
        // the right side's last runs down to the bottom right
        near("right side's foot", Offset(210f, 120f), tethers.last().second)
        // none without the 16 points or a view
        assertTrue(meshTethers(mesh.take(30), zoomed).isEmpty())
        assertTrue(meshTethers(mesh, listOf(1f, 0f)).isEmpty())
    }

    @Test
    fun snappingsPageReadsAndSetsAsMeasured() {
        // at first: distance 3 (shown "3", its thumb near the left), velocity Max at the right
        assertEquals("3", snapDistanceText(SNAP_DISTANCE_FIRST))
        assertEquals("Max", snapVelocityText(SNAP_VELOCITY_MOST))
        assertEquals("4", snapVelocityText(4f))
        assertEquals(SNAP_DISTANCE_FIRST, snapDistanceAt(snapDistanceFraction(SNAP_DISTANCE_FIRST)), 0f)
        assertEquals(1f, snapDistanceAt(-1f), 0f)
        assertEquals(50f, snapDistanceAt(2f), 0f)
        assertEquals(SNAP_VELOCITY_MOST, snapVelocityAt(1f), 0f)
        // on the 390-pt phone: the sheet 8 in, its group 15.3 in, the track from 15.4 in to 17.4 from the group's right
        val k = TransformPageSize
        val group = 390f - 16f - k.GroupInset.value * 2
        val trackLeft = 8f + k.GroupInset.value + k.TrackStart.value
        val track = group - k.TrackStart.value - k.TrackEnd.value
        val thumbLeft = { v: Float -> trackLeft + (track - k.ThumbWide.value) * v }
        // Distance's thumb from 48.7 (ours on a 1-to-50 scale 2 to the right), Velocity's at Max ending at 349.3
        assertEquals(48.7f, thumbLeft(snapDistanceFraction(SNAP_DISTANCE_FIRST)), 2.5f)
        assertEquals(349.3f, thumbLeft(1f) + k.ThumbWide.value, 0.3f)
        // the groups' rows where measured: Magnetics 549, Snapping 591, Distance 667, Velocity 730 (sheet top 448)
        assertEquals(549f, 448f + k.SwitchesTop.value, 0.5f)
        assertEquals(591f, 448f + k.SwitchesTop.value + k.Row.value, 1f)
        assertEquals(667f, 448f + k.SlidersTop.value, 0.5f)
        assertEquals(730f, 448f + k.SlidersTop.value + k.SliderRow.value, 1f)
        // the groups 85 and 127 tall
        assertEquals(85f, k.Row.value * 2, 0.5f)
        assertEquals(127f, k.SliderRow.value * 2, 0.5f)
        assertEquals(836f, 448f + k.SnappingTall.value, 0.5f)
    }

    @Test
    fun interpolationsPageListsTheThreeBilinearFirstChosen() {
        assertEquals(listOf("Nearest neighbor", "Bilinear", "Bicubic"), INTERPOLATIONS.map { it.second })
        assertEquals("Interpolation: Bilinear", interpolationRowText(io.github.artcraftandroid.procraft.core.Interpolation.BILINEAR))
        assertEquals("Interpolation: Nearest neighbor", interpolationRowText(io.github.artcraftandroid.procraft.core.Interpolation.NEAREST))
        // rows at 662, 704 and 746 under a sheet whose top is 588
        val k = TransformPageSize
        for ((i, y) in listOf(662f, 704f, 746f).withIndex()) assertEquals(y, 588f + k.InterpolationsTop.value + k.Row.value * i, 1f)
        assertEquals(836f, 588f + k.InterpolationTall.value, 0.5f)
        // a page's sheet is the tools' sheet at its own height; Snapping's button now opens its page
        assertEquals(listOf("Tools", "Snapping", "Interpolation"), TransformPage.entries.map { it.name })
        assertEquals("Snapping", transformToolNames(false)[0])
    }

    @Test
    fun thePagesLinesStandAtTheirRowsMeetings() {
        // they were drawn in a box of no height, so none showed: now drawn over the group where the rows meet
        val k = TransformPageSize
        assertEquals(listOf(k.Row), pageLineTops(listOf(k.Row, k.Row)))
        assertEquals(listOf(k.SliderRow), pageLineTops(listOf(k.SliderRow, k.SliderRow)))
        assertEquals(listOf(k.Row, k.Row * 2), pageLineTops(INTERPOLATIONS.map { k.Row }))
        assertEquals(emptyList<Any>(), pageLineTops(listOf(k.Row)))
        assertEquals(1f, k.Line.value, 0f)
        // shot 53: the lines from 38.7 to 351 across the group's 23.3 to 366.3 (15.4 in from each side)
        assertEquals(15.4f, k.LineInset.value, 0.1f)
        // shot 53b: none beside the chosen row (Bilinear, the middle one, has neither)
        val three = INTERPOLATIONS.map { k.Row }
        assertEquals(emptyList<Any>(), pageLineTops(three, 1))
        assertEquals(listOf(k.Row * 2), pageLineTops(three, 0))
        assertEquals(listOf(k.Row), pageLineTops(three, 2))
    }
}
