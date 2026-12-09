package io.github.artcraftandroid.procraft.canvas

import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Brush files waiting for a canvas are marked as being read before they are: one that closes the
 * app as it is read is let go at the next canvas, not read (and the app closed) at every one.
 */
class PendingBrushFilesTest {
    private fun folder(vararg names: String): File {
        val dir = Files.createTempDirectory("pending-brushes").toFile()
        for (n in names) File(dir, n).writeText(n)
        return dir
    }

    @Test
    fun theOldestIsTakenMarkedAsBeingRead() {
        val dir = folder(pendingBrushFileName(9, "Late.brushset"), pendingBrushFileName(3, "Fur.brushset"))
        val (f, name) = takePendingBrushFile(dir)!!
        assertEquals("3-Fur.brushset", name)
        assertEquals("$PENDING_BRUSH_READING$name", f.name)
        // still whole, under its mark only
        assertEquals(name, f.readText())
        assertFalse(File(dir, name).exists())
        // the next one taken meanwhile is the other, never the one being read
        assertEquals("9-Late.brushset", takePendingBrushFile(dir)!!.second)
        assertNull(takePendingBrushFile(dir))
        dir.deleteRecursively()
    }

    @Test
    fun oneThatClosedTheAppIsLetGoNotReadAgain() {
        val dir = folder(pendingBrushFileName(1, "Hair.brushset"), pendingBrushFileName(2, "Next.bundle"))
        // taken, then the app closed as it was read: the mark stays
        val (crashed, _) = takePendingBrushFile(dir)!!
        assertTrue(crashed.exists())
        // the next canvas: it is let go and told, and the others are read as before
        assertEquals(1, dropUnreadPendingBrushFiles(dir))
        assertFalse(crashed.exists())
        assertEquals("2-Next.bundle", takePendingBrushFile(dir)!!.second)
        assertNull(takePendingBrushFile(dir))
        dir.deleteRecursively()
    }

    @Test
    fun oneWhoseCanvasClosedFirstWaitsForTheNext() {
        val dir = folder(pendingBrushFileName(5, "Inks.abr"))
        val (f, name) = takePendingBrushFile(dir)!!
        assertTrue(putBackPendingBrushFile(f, name))
        assertEquals(0, dropUnreadPendingBrushFiles(dir))
        assertEquals("5-Inks.abr", takePendingBrushFile(dir)!!.second)
        dir.deleteRecursively()
    }

    @Test
    fun noneWaitingIsNone() {
        val dir = folder()
        assertNull(takePendingBrushFile(dir))
        assertEquals(0, dropUnreadPendingBrushFiles(dir))
        dir.deleteRecursively()
        // the folder not made yet
        assertNull(takePendingBrushFile(dir))
        assertEquals(0, dropUnreadPendingBrushFiles(dir))
    }
}
