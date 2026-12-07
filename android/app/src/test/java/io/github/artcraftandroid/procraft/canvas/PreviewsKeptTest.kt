package io.github.artcraftandroid.procraft.canvas

import org.junit.Assert.assertEquals
import org.junit.Test

class PreviewsKeptTest {
    @Test
    fun anotherArtworkKeepsTheRowsWhoseBrushStillLooksSo() {
        val kept = mapOf<String, ULong?>("0-0" to 1uL, "0-1" to 2uL, "0-2" to 3uL, "1-0" to null, "2-5" to 9uL)
        // 0-1's brush changed, 0-2's place holds another, 1-0 is a plugin's engine's, 2-5 is gone
        val now = mapOf<String, ULong?>("0-0" to 1uL, "0-1" to 7uL, "0-2" to 1uL, "1-0" to null, "2-5" to null)
        assertEquals(setOf("0-1", "0-2", "1-0", "2-5"), previewsLookingOtherwise(kept, now))
        assertEquals(emptySet<String>(), previewsLookingOtherwise(mapOf("0-0" to 1uL), mapOf("0-0" to 1uL)))
        assertEquals(setOf("0-0"), previewsLookingOtherwise(mapOf("0-0" to 1uL), emptyMap()))
    }
}
