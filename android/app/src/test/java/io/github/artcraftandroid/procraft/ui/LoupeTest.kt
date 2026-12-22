package io.github.artcraftandroid.procraft.ui

import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.unit.IntOffset
import io.github.artcraftandroid.procraft.canvas.LOUPE_LIFT_DP
import io.github.artcraftandroid.procraft.canvas.PickState
import io.github.artcraftandroid.procraft.canvas.loupeLift
import org.junit.Assert.assertEquals
import org.junit.Test

class LoupeTest {
    @Test
    fun aFingersLoupeIsFortyAboveItAndAPensOnItsTip() {
        assertEquals(40f, LOUPE_LIFT_DP)
        assertEquals(40f, loupeLift(pen = false))
        assertEquals(0f, loupeLift(pen = true))
        // a pick opened without saying is a finger's
        assertEquals(40f, PickState(0f, 0f, null, null).lift)
    }

    @Test
    fun theLoupesMiddleIsWhereThePointIsLifted() {
        // two pixels a dp: a finger's 80 pixels above the point, a pen's on it
        assertEquals(IntOffset(300, 120), loupeMiddle(PickState(300f, 200f, null, null, lift = loupeLift(pen = false)), 2f))
        assertEquals(IntOffset(300, 200), loupeMiddle(PickState(300f, 200f, null, null, lift = loupeLift(pen = true)), 2f))
        // on the reference window's picture as on the canvas
        assertEquals(IntOffset(10, 0), loupeMiddle(PickState(10f, 120f, null, null, fromReference = true, lift = loupeLift(pen = false)), 3f))
    }

    /** A second finger's tap switches the eyedropper to the current layer alone: the notice says which. */
    @Test
    fun theNoticeNamesWhatTheEyedropperReads() {
        assertEquals("Picking color from canvas", pickingNotice(fromReference = false, fromLayer = false))
        assertEquals("Picking color from active layer", pickingNotice(fromReference = false, fromLayer = true))
        assertEquals("Picking color from reference", pickingNotice(fromReference = true, fromLayer = false))
        // on the reference window's picture there is no layer to switch to
        assertEquals("Picking color from reference", pickingNotice(fromReference = true, fromLayer = true))
        assertEquals(false, PickState(0f, 0f, null, null).fromLayer)
    }

    /** Each switch while it is open swells the loupe and names the colour again; what it opened with is no switch, and over nothing painted the colour stays. */
    @Test
    fun aSwitchSwellsTheLoupeAndNamesTheColour() {
        // (any picture: only whether there is one counts)
        val kind = ImageBitmap::class.java
        val picture = java.lang.reflect.Proxy.newProxyInstance(kind.classLoader, arrayOf(kind)) { _, _, _ -> null } as ImageBitmap
        val opened = PickState(0f, 0f, null, null, lift = 0f)
        // a plugin may have it open on the layer
        val first = opened.read(1f, 2f, picture, 0xFF0000, fromLayer = true)
        assertEquals(0, first.switched)
        assertEquals(true, first.names(opened))
        assertEquals(0f, first.lift)
        val moved = first.read(3f, 2f, picture, 0xFF0000, fromLayer = true)
        assertEquals(false, moved.names(first))
        val switched = moved.read(3f, 2f, picture, 0xFF0000, fromLayer = false)
        assertEquals(1, switched.switched)
        assertEquals(true, switched.names(moved))
        val clear = switched.read(3f, 2f, picture, null, fromLayer = true)
        assertEquals(2, clear.switched)
        assertEquals(0xFF0000, clear.rgb)
        assertEquals(false, opened.read(1f, 2f, picture, null, fromLayer = true).names(opened))
    }
}
