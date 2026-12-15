package io.github.artcraftandroid.procraft.ui

import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/** Discord: the Reference window showed a stroke's line only once the stroke ended. */
class ReferenceFollowTest {
    private fun source(path: String) = File("src/main/java/io/github/artcraftandroid/procraft/$path").readText()

    @Test
    fun theReferenceWindowFollowsTheCanvasAsItIsDrawn() {
        // read again whenever the core says the canvas was drawn anew, twenty times a second at most
        val model = source("canvas/CanvasViewModel.kt")
        assertTrue(model.contains("const val REFERENCE_INTERVAL_MS = 50L"))
        assertTrue(model.substringAfter("suspend fun follow()").substringBefore("fun refresh()").contains("s.referenceCanvasChanged()"))
        assertTrue(source("ui/ReferenceUi.kt").contains("LaunchedEffect(w) { w.follow() }"))
    }
}
