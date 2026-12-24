package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Test

/** The layer list's swipes, groups and menus, as measured on a 390 × 844-pt phone. */
class PocketLayerListTest {
    private fun near(what: String, want: Float, got: Dp, within: Float = 0.75f) = assertEquals(what, want, got.value, within)
    private val rows = LayerListSize.RowsX

    @Test
    fun aSwipedRowShowsItsThreeButtonsAsMeasured() {
        // Lock 127-205, Duplicate 208-286, Delete 289-367, each the row's height; the name slides from 153 to -93
        val xs = swipeButtonsX()
        near("lock", 127f, rows + xs[0], 1f)
        near("duplicate", 208f, rows + xs[1], 1f)
        near("delete", 289f, rows + xs[2], 1f)
        near("delete right", 367f, rows + xs[2] + LayerListSize.SwipeButton, 1f)
        near("button", 78f, LayerListSize.SwipeButton)
        near("name", -93f, PocketSize.LayerNameX - LayerListSize.SwipeShift)
    }

    @Test
    fun groupRowsAndTheirLayersSitAsMeasured() {
        near("layer row", 66f, layerRowHeight(group = false, collapsed = false))
        near("open group", 42f, layerRowHeight(group = true, collapsed = false))
        near("closed group", 79f, layerRowHeight(group = true, collapsed = true))
        // the bar 4 tall across 32-125; the miniature 93 × 70 at (32, 459) in a row from 455
        near("bar", 32f, rows + LayerListSize.GroupBarX)
        near("bar right", 125f, rows + LayerListSize.GroupBarX + LayerListSize.GroupBarWidth)
        near("mini", 32f, rows + LayerListSize.MiniX)
        near("mini top", 459f, 455.dp + LayerListSize.MiniTop)
        near("mini height", 70f, LayerListSize.MiniHeight)
        // a group's layers: 21 further in, thumbnails from 52, names from 173
        near("thumb in a group", 52f, rows + LayerListSize.Depth + 3.7.dp, 1f)
        near("name in a group", 173f, PocketSize.LayerNameX + LayerListSize.Depth, 1.5f)
    }

    private data class L(val id: ULong, val parent: ULong?, val collapsed: Boolean = false)

    @Test
    fun aClosedGroupHidesItsLayersAndOpenOnesIndentThem() {
        val group = L(1u, null)
        val inner = L(2u, 1u)
        val deeper = L(3u, 2u)
        val top = L(4u, null)
        val open = layerLines(listOf(top, group, inner, deeper), { it.id }, { it.parent }, { it.collapsed })
        assertEquals(listOf(4uL to 0, 1uL to 0, 2uL to 1, 3uL to 2), open.map { (l, d) -> l.id to d })
        val closed = layerLines(listOf(top, group.copy(collapsed = true), inner, deeper), { it.id }, { it.parent }, { it.collapsed })
        assertEquals(listOf(4uL, 1uL), closed.map { it.first.id })
        val innerClosed = layerLines(listOf(group, inner.copy(collapsed = true), deeper), { it.id }, { it.parent }, { it.collapsed })
        assertEquals(listOf(1uL, 2uL), innerClosed.map { it.first.id })
    }

    @Test
    fun deleteNeverDoesNothingInSilence() {
        assertEquals(DeleteDoes.DELETE, deleteDoes(alone = false, locked = false))
        assertEquals("a locked one is told about", DeleteDoes.TELL, deleteDoes(alone = false, locked = true))
        assertEquals("the only layer is cleared", DeleteDoes.CLEAR, deleteDoes(alone = true, locked = false))
        assertEquals("the only layer, locked, is told about", DeleteDoes.TELL, deleteDoes(alone = true, locked = true))
        var unlocked = false
        val alert = lockedDeleteAlert { unlocked = true }
        alert.onAct()
        assertEquals("the alert's button unlocks", true, unlocked)
    }

    @Test
    fun lockedLayersAreFoundInsideTheGroupsChosen() {
        val layers = listOf(L(1u, null), L(2u, 1u), L(3u, 2u), L(4u, null))
        fun found(chosen: Set<ULong>, locked: Set<ULong>) = lockedAmong(layers, { it.id in chosen }, { it.id }, { it.parent }, { it.id in locked })
        assertEquals(listOf(3uL), found(setOf(1uL), setOf(3uL)))
        assertEquals("one beside what is chosen doesn't count", emptyList<ULong>(), found(setOf(1uL), setOf(4uL)))
        assertEquals(listOf(4uL), found(setOf(4uL), setOf(3uL, 4uL)))
        assertEquals("a group around it, not chosen, is no matter of its own", listOf(2uL), found(setOf(2uL), setOf(1uL, 2uL)))
    }

    @Test
    fun theMenusOpenWhereMeasured() {
        // Layer Actions: Select All | Share, Duplicate | Delete, 254 × 222 at (16, 445)
        val one = layerActionNames(several = false)
        assertEquals(listOf(listOf("Select All"), listOf("Share", "Duplicate"), listOf("Delete")), one)
        val more = Anchor(270.dp, 403.dp, 313.dp, 446.dp)
        val h = glassMenuHeight(one.map { it.size })
        near("actions height", 222f, h)
        val (x, y) = glassMenuOrigin(more, h, 844.dp)
        near("actions x", 16f, x)
        near("actions y", 445f, y)
        // several picked: Deselect All | Group, Merge | Share, Duplicate | Delete, 254 × 325
        val several = layerActionNames(several = true)
        assertEquals(listOf("Deselect All", "Group", "Merge", "Share", "Duplicate", "Delete"), several.flatten())
        near("several height", 325f, glassMenuHeight(several.map { it.size }))
        // a group's menu: Rename, Ungroup, Flatten, 196 × 130 at (28, 411) for the row 455-497
        assertEquals(listOf("Rename", "Ungroup", "Flatten"), GROUP_OPTIONS)
        val (gx, gy) = plainMenuOrigin(rows, 476.dp, GROUP_OPTIONS.size, 844.dp, 47.dp)
        near("group menu x", 28f, gx)
        near("group menu y", 411f, gy)
        near("group menu height", 130f, plainMenuHeight(3))
        near("plain width", 196f, MenuSize.PlainWidth)
        near("plain row", 180f, MenuSize.PlainRowWidth)
        // a layer's options: 12 rows, 196 × 472 at (28, 252) for the row 455-521
        val (_, oy) = plainMenuOrigin(rows, 488.dp, LAYER_OPTIONS.size, 844.dp, 47.dp)
        near("options height", 472f, plainMenuHeight(LAYER_OPTIONS.size))
        near("options y", 252f, oy)
    }
}
