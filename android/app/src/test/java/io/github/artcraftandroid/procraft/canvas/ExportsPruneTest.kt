package io.github.artcraftandroid.procraft.canvas

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.file.Files

class ExportsPruneTest {
    private fun file(dir: File, name: String, bytes: Int, at: Long): File =
        File(dir, name).apply { parentFile?.mkdirs(); writeBytes(ByteArray(bytes)); setLastModified(at) }

    /**
     * GitHub #543: what Share and the exports left in the cache stayed there for good, every share
     * and brush export more. A day on, it goes; what is newer and the clipboard's copy stay.
     */
    @Test
    fun exportsADayOldGoAndTheRestStays() {
        val dir = Files.createTempDirectory("exports").toFile()
        val now = 1_800_000_000_000L
        val old = now - EXPORTS_KEPT_MS - 60_000
        val shared = file(dir, "Untitled Artwork.procraft", 300_000, old)
        val brushes = File(dir, "1234").apply { mkdirs() }
        file(brushes, "Brush.brush", 20_000, old)
        brushes.setLastModified(old)
        val fresh = file(dir, "procraft-log.txt", 5_000, now - 60_000)
        val clipboard = File(dir, "clipboard").apply { mkdirs() }
        file(clipboard, "copy.png", 7_000, old)
        clipboard.setLastModified(old)

        val freed = pruneExports(dir, now)

        assertEquals(320_000L, freed)
        assertFalse(shared.exists())
        assertFalse(brushes.exists())
        assertTrue(fresh.exists())
        assertTrue(File(clipboard, "copy.png").exists())
        // a second pass a day on leaves only the clipboard's copy
        assertEquals(5_000L, pruneExports(dir, now + EXPORTS_KEPT_MS))
        assertEquals(listOf("clipboard"), dir.list()!!.toList())
        dir.deleteRecursively()
    }

    @Test
    fun aFolderStaysWhileAnyFileInItIsNew() {
        val dir = Files.createTempDirectory("exports").toFile()
        val now = 1_800_000_000_000L
        val folder = File(dir, "layers").apply { mkdirs() }
        file(folder, "a.png", 1_000, now - 3 * EXPORTS_KEPT_MS)
        file(folder, "b.png", 1_000, now - 1_000)
        folder.setLastModified(now - 3 * EXPORTS_KEPT_MS)
        assertEquals(0L, pruneExports(dir, now))
        assertTrue(File(folder, "a.png").exists())
        // a missing folder frees nothing
        assertEquals(0L, pruneExports(File(dir, "none"), now))
        dir.deleteRecursively()
    }
}
