package io.github.artcraftandroid.procraft.ui

import android.app.Application
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextReplacement
import io.github.artcraftandroid.procraft.forgetLanguage
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/**
 * GitHub #610 (a tablet, the colour panel floating, Compact and Cards): a palette couldn't be renamed, from its "..."
 * nor by holding it. Docked, a tap on its name renamed it in place; floating, the name was only words. Now both
 * headers are one ([PaletteHeader]): a tap on the name types it over, kept at the keyboard's return. No menu row and
 * no hold renames it (the menu stays Set as active, Duplicate, Share and Delete).
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class PaletteRenameTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @Before
    fun english() = forgetLanguage()

    private var renaming by mutableStateOf(false)
    private var named: String? = null

    private fun show(floating: Boolean) {
        compose.setContent {
            PaletteHeader("Basics", isDefault = true, floating = floating, renaming = renaming, onTap = { renaming = true }, onRenamed = { named = it; renaming = false }) {}
        }
    }

    private fun renamesByATapOnItsName(floating: Boolean) {
        show(floating)
        assertFalse(renaming)
        compose.onNodeWithText("Basics").performClick()
        compose.waitForIdle()
        assertTrue("a tap on the name types it", renaming)
        val field = compose.onNode(hasSetTextAction())
        field.performTextReplacement("Skin tones")
        field.performImeAction()
        compose.waitForIdle()
        assertEquals("Skin tones", named)
        assertFalse("and puts the name back as words", renaming)
    }

    @Test
    fun aFloatingPanelsPaletteRenamesByATapOnItsName() = renamesByATapOnItsName(floating = true)

    @Test
    fun aDockedPanelsPaletteRenamesByATapOnItsName() = renamesByATapOnItsName(floating = false)

    @Test
    fun untappedItIsItsName() {
        show(floating = true)
        compose.onNodeWithText("Basics").assertExists()
        assertNull(named)
    }

    /** Both palettes' views use the one header, and their Compact and Cards are in the interface's language. */
    @Test
    fun bothViewsShareTheHeaderAndTranslateCompactAndCards() {
        val panel = File("src/main/java/io/github/artcraftandroid/procraft/ui/ColorPanel.kt").readText()
        assertEquals(1, Regex("""PaletteHeader\(p\.name, i == vm\.defaultPalette, floating = true,""").findAll(panel).count())
        assertEquals(1, Regex("""PaletteHeader\(p\.name, i == vm\.defaultPalette, floating = false,""").findAll(panel).count())
        assertTrue(panel.contains("""listOf(tr("Compact"), tr("Cards"))"""))
        assertTrue(panel.contains("val label = tr(key)"))
        assertFalse("no Cards left untranslated", panel.contains(""""Compact"), "Cards")"""))
    }
}
