package io.github.artcraftandroid.procraftpocket

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Lists that scroll stand within the screen: their last rows reachable on a short or turned phone (Discord: the pen settings). */
class PocketScrollRoomTest {
    @Test
    fun theStudiosPaneAndIconsEndAtTheScreensFoot() {
        assertEquals(844f, (PocketSize.StudioPaneTop + studioPaneHeight(844.dp, 0.dp)).value, 0.01f)
        // above a phone's buttons
        assertEquals(844f - 48f, (PocketSize.StudioPaneTop + studioPaneHeight(844.dp, 48.dp)).value, 0.01f)
        assertEquals(640f, (24.dp + PocketSize.StudioRailTop + studioRailHeight(640.dp, 24.dp, 0.dp)).value, 0.01f)
        assertEquals(0f, studioPaneHeight(300.dp, 0.dp).value, 0f)
    }

    @Test
    fun liquifyModesScrollOnATurnedPhoneAndStandWholeOnAnUprightOne() {
        val rows = AdjustSize.ModeRow * LIQUIFY_WAYS.size + GuideSize.Line * (LIQUIFY_WAYS.size - 1)
        val turned = cardFrame(844.dp, 390.dp, AdjustSize.ModesHeight)
        val room = liquifyModesRoom(turned)
        assertTrue("the ways ($rows) outrun the turned card's room ($room): they scroll", room < rows)
        assertTrue("and end on the card", AdjustSize.ModesTop + room <= turned.height)
        // upright, the card is its measured height and the ways stand whole, unscrolled
        val upright = cardFrame(390.dp, 844.dp, AdjustSize.ModesHeight)
        assertEquals(AdjustSize.ModesHeight.value, upright.height.value, 0.01f)
        assertTrue(liquifyModesRoom(upright) >= rows)
    }

    @Test
    fun aMenuStandsToTheScreensFoot() {
        assertEquals(390f - MenuSize.BottomMargin.value, menuRoom(390.dp, 0.dp).value, 0.01f)
        assertEquals(MenuSize.PlainRow.value, menuRoom(390.dp, 400.dp).value, 0.01f)
    }
}
