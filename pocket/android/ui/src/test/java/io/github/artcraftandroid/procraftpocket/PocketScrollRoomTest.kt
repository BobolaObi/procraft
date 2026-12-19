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
    fun aTurnedScreensCardEndsAboveItsTaskbar() {
        // a Legion tablet on its side: 1024 x 640, its taskbar the last 50
        val (wide, tall, taskbar) = Triple(1024.dp, 640.dp, 50.dp)
        for (card in listOf(
            landscapeCard(wide, tall, 0.dp, taskbar),
            // one as tall as it asks, where that fits; and one that asks for more than there is
            landscapeCard(wide, tall, 0.dp, taskbar, cardHeight = 93.dp),
            landscapeCard(wide, tall, 0.dp, taskbar, cardHeight = 900.dp),
        )) {
            assertTrue("the card ends at ${card.y + card.height}", card.y + card.height <= tall - taskbar - PocketSize.CardBottom)
        }
        assertEquals((tall - taskbar - PocketSize.CardTop - PocketSize.CardBottom).value, landscapeCard(wide, tall, 0.dp, taskbar).height.value, 0.01f)
        assertEquals(93f, landscapeCard(wide, tall, 0.dp, taskbar, cardHeight = 93.dp).height.value, 0.01f)
        // without one (a phone on its side keeps its buttons at its end): as measured
        assertEquals((tall - PocketSize.CardTop - PocketSize.CardBottom).value, landscapeCard(wide, tall, 0.dp, 0.dp).height.value, 0.01f)
        // a taskbar taller than the screen leaves no card, rather than one of less than nothing
        assertEquals(0f, landscapeCard(wide, 60.dp, 0.dp, taskbar).height.value, 0f)
    }

    @Test
    fun aMenuStandsToTheScreensFoot() {
        assertEquals(390f - MenuSize.BottomMargin.value, menuRoom(390.dp, 0.dp).value, 0.01f)
        assertEquals(MenuSize.PlainRow.value, menuRoom(390.dp, 400.dp).value, 0.01f)
    }

    @Test
    fun aMenuOverThePhonesButtonsIsRaisedAboveThem() {
        // a layer's twelve options (472 tall) from a low row on a 640 screen: placed at 160 by the whole screen, they
        // ran to 632, under buttons from 592; raised to end 8 above them
        assertEquals(592f - 8f - 472f, menuTop(160.dp, 472.dp, 592.dp, 24.dp).value, 0.01f)
        // one that ends above them stays where it was put
        assertEquals(100f, menuTop(100.dp, 300.dp, 592.dp, 24.dp).value, 0.01f)
        // too tall for the room: no higher than the status bar's foot, and it scrolls in what is left
        assertEquals(24f, menuTop(160.dp, 800.dp, 592.dp, 24.dp).value, 0.01f)
        assertEquals(592f - 24f - 8f, menuRoom(592.dp, 24.dp).value, 0.01f)
        // never raised above where it was put when that was already higher (a menu over its button at 16)
        assertEquals(16f, menuTop(16.dp, 800.dp, 592.dp, 24.dp).value, 0.01f)
        assertEquals(MenuSize.GlassInset * 2 + MenuSize.PlainRow * 12, menuHeight(MenuShown(listOf(List(12) { MenuItem("") {} }), 0.dp, 0.dp, plain = true)))
    }

    @Test
    fun customCanvasRowsEndAboveThePhonesButtonsAndTheKeypad() {
        val (screen, top) = 640.dp to 24.dp
        assertEquals(640f - 24f - CustomSize.RowsTop.value - 48f, customRowsHeight(screen, top, 48.dp, keypad = false).value, 0.01f)
        assertEquals(640f - 24f - CustomSize.RowsTop.value - 48f - CustomSize.KeypadHeight.value, customRowsHeight(screen, top, 48.dp, keypad = true).value, 0.01f)
        assertEquals(0f, customRowsHeight(300.dp, top, 48.dp, keypad = true).value, 0f)
    }
}
