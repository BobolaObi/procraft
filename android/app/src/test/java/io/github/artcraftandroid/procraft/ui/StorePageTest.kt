package io.github.artcraftandroid.procraft.ui

import android.app.Application
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.activity.ComponentActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.test.getUnclippedBoundsInRoot
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.canvas.StorePictures
import io.github.artcraftandroid.procraft.core.ReadmeBlock
import io.github.artcraftandroid.procraft.core.ReadmeRun
import io.github.artcraftandroid.procraft.core.RegistryCard
import io.github.artcraftandroid.procraft.core.RegistryLine
import io.github.artcraftandroid.procraft.core.RegistryPage
import io.github.artcraftandroid.procraft.forgetLanguage
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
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
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.ByteArrayOutputStream
import java.io.File

/**
 * A plugin's page in the store: its lines and buttons in their order and nothing else, a line tapped anywhere opening
 * its page, a README's words in their styles, and only web pages opened. PROCRAFT_DUMP (a folder) keeps what a listed
 * plugin's, an installed one's and one with an update look like, dark and light.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w800dp-h1600dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class StorePageTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @Before
    fun english() = forgetLanguage()

    private fun level(n: Int) = n.toUByte()

    private fun words(text: String) = listOf(ReadmeRun(text))

    private val readme = listOf(
        ReadmeBlock.Heading(level(1), words("Grid tools")),
        ReadmeBlock.Paragraph(
            listOf(
                ReadmeRun("Lays a "), ReadmeRun("grid", bold = true), ReadmeRun(" over the canvas, "), ReadmeRun("as fine as you like", italic = true),
                ReadmeRun(", with "), ReadmeRun("snap", code = true), ReadmeRun(" on. See "), ReadmeRun("the guide", link = "https://example.com/guide"), ReadmeRun("."),
            ),
        ),
        ReadmeBlock.Picture("The grid over a canvas", "shot"),
        ReadmeBlock.Heading(level(2), words("What it adds")),
        ReadmeBlock.Item(level(0), null, words("Square and isometric grids")),
        ReadmeBlock.Item(level(1), null, words("each with a colour of its own, which it keeps for the next canvas you open with it")),
        ReadmeBlock.Item(level(2), null, listOf(ReadmeRun("and a "), ReadmeRun("width", bold = true))),
        ReadmeBlock.Item(level(0), 1u, words("Turn it on")),
        ReadmeBlock.Item(level(0), 2u, words("Pick a grid")),
        ReadmeBlock.Heading(level(3), words("In its files")),
        ReadmeBlock.Quote(words("A grid is kept with its canvas, so it is there again the next time you open it, on any device.")),
        ReadmeBlock.Code("{\n  \"grid\": \"square\",\n  \"size\": 64\n}"),
        ReadmeBlock.Rule,
        ReadmeBlock.Paragraph(words("Made with care.")),
    )

    private fun page(installed: String? = null, update: Boolean = false, repo: Boolean = true) = RegistryPage(
        card = RegistryCard(
            id = "jane.grid", name = "Grid tools", author = "Jane", authorLine = "By Jane", description = "Grids to draw on, square or isometric.",
            repo = "jane/grid", downloads = 4321uL, downloadsCount = "4,321", downloadsText = "4,321 downloads",
            updatedText = "Updated 3 days ago", tags = emptyList(), installed = installed, update = update, badge = null,
        ),
        versionLine = RegistryLine("Version: ", "1.0.25", installed?.let { " (currently installed: $it)" }.orEmpty()),
        authorLine = RegistryLine("By ", "Jane"), authorUrl = "https://example.com/jane",
        repoLine = if (repo) RegistryLine("Repository: ", "https://github.com/jane/grid") else null, repoUrl = if (repo) "https://github.com/jane/grid" else null,
        updatedLine = RegistryLine("Last update: ", "3 days ago"),
        restrictedNote = null, readme = readme, notes = if (update) listOf(ReadmeBlock.Item(level(0), null, words("A finer grid."))) else emptyList(), note = null,
    )

    private fun pictures(read: (String) -> ByteArray?) = StorePictures(CoroutineScope(Dispatchers.Unconfined), Dispatchers.Unconfined, read = read)

    private fun show(page: RegistryPage, installs: () -> Unit = {}, removes: () -> Unit = {}) {
        val pictures = pictures { null }
        compose.setContent { StorePage(page, false, pictures, storePageInks(), installs, removes, Modifier.width(400.dp)) }
        compose.waitForIdle()
    }

    private fun top(text: String) = compose.onNodeWithText(text).getUnclippedBoundsInRoot().top

    private fun opened(): String? = shadowOf(compose.activity.application).nextStartedActivity?.takeIf { it.action == Intent.ACTION_VIEW }?.dataString

    @Test
    fun theButtonsAreThoseOfAPluginNotInstalledInstalledOrWithAnUpdate() {
        val (install, update, remove, copy) = StorePageButton.entries
        assertEquals(listOf(install, copy), storePageButtons(page()))
        assertEquals(listOf(remove, copy), storePageButtons(page("1.0.25")))
        assertEquals(listOf(update, remove, copy), storePageButtons(page("1.0.0", update = true)))
        // no address: nothing to copy
        assertEquals(listOf(install), storePageButtons(page(repo = false)))
    }

    @Test
    fun aPageShowsItsFactsThenItsButtonsThenItsReadmeAndNothingElse() {
        var (installs, removes) = 0 to 0
        show(page("1.0.0", update = true), { installs++ }, { removes++ })
        val order = listOf(
            "Grid tools".let { compose.onAllNodesWithTextTop(it) }, top("4,321"), top("Version: 1.0.25 (currently installed: 1.0.0)"), top("By Jane"),
            top("Repository: https://github.com/jane/grid"), top("Last update: 3 days ago"), top("Grids to draw on, square or isometric."),
            top("Update"), top("What's new"), top("A finer grid."), top("What it adds"),
        )
        assertEquals(order.sorted(), order)
        for (gone in listOf("What it can do", "Turn on", "Turn off", "Donate", "Support the author", "Install")) compose.onNodeWithText(gone).assertDoesNotExist()
        assertEquals(top("Update"), top("Remove"))
        assertEquals(top("Update"), top("Copy link"))
        compose.onNodeWithText("Update").performClick()
        compose.onNodeWithText("Remove").performClick()
        assertEquals(1 to 1, installs to removes)
        compose.onNodeWithText("Copy link").performClick()
        compose.onNodeWithText("Link copied").assertExists()
    }

    /** Without a count (the core gives none for now) the version is right under the name, no gap between them. */
    @Test
    fun aPageWithoutACountHasNoGapWhereItWas() {
        show(page().let { it.copy(card = it.card.copy(downloadsCount = null, downloadsText = null)) })
        // (the first: its README's heading has the same words)
        val name = compose.onAllNodes(androidx.compose.ui.test.hasText("Grid tools"))[0].getUnclippedBoundsInRoot()
        assertEquals(14f, (top("Version: 1.0.25") - name.bottom).value, 1f)
    }

    /** "Installed" reads on its tint, on a page and on a card, in both looks. */
    @Test
    fun installedReadsOnItsGroundDarkAndLight() {
        try {
            for (light in listOf(false, true)) {
                Pc.light = light
                val look = storeWindowLook()
                for (under in listOf(look.fill, look.group.compositeOver(look.fill))) {
                    val ground = flairGround(look.faint).compositeOver(under)
                    val (hi, lo) = listOf(look.page.flair.luminance(), ground.luminance()).sortedDescending()
                    assertTrue("light: $light, ${(hi + 0.05f) / (lo + 0.05f)}", (hi + 0.05f) / (lo + 0.05f) >= 4.5f)
                }
            }
        } finally {
            Pc.light = false
        }
    }

    /** Only the lines that open a page have a link's colour: who made it and its repository. */
    @Test
    fun whenItWasUpdatedIsPlainWords() {
        assertEquals(listOf("By ", "Repository: "), storePageLines(page()).filter { it.second != null }.map { it.first.label })
    }

    private fun androidx.compose.ui.test.junit4.ComposeTestRule.onAllNodesWithTextTop(text: String) =
        onAllNodes(androidx.compose.ui.test.hasText(text))[0].getUnclippedBoundsInRoot().top

    @Test
    fun whatIsNewIsNotThereWithoutAnUpdateAndALineOpensItsPageTappedAnywhere() {
        show(page("1.0.25"))
        compose.onNodeWithText("What's new").assertDoesNotExist()
        for ((line, to) in listOf(
            "By Jane" to "https://example.com/jane", "Repository: https://github.com/jane/grid" to "https://github.com/jane/grid",
            "Last update: 3 days ago" to null, "Version: 1.0.25 (currently installed: 1.0.25)" to null,
        )) {
            // (its middle: past the words of a short one)
            compose.onNodeWithText(line).performClick()
            assertEquals(line, to, opened())
        }
    }

    @Test
    fun aReadmesWordsKeepTheirStylesAndTheirLinks() {
        val went = mutableListOf<String>()
        val said = readmeWords((readme[1] as ReadmeBlock.Paragraph).words, Color.Blue, Color.Gray) { went += it }
        assertEquals("Lays a grid over the canvas, as fine as you like, with snap on. See the guide.", said.text)
        fun styled(ok: (androidx.compose.ui.text.SpanStyle) -> Boolean) = said.spanStyles.filter { ok(it.item) }.map { said.text.substring(it.start, it.end) }
        assertEquals(listOf("grid"), styled { it.fontWeight == FontWeight.Bold })
        assertEquals(listOf("as fine as you like"), styled { it.fontStyle == FontStyle.Italic })
        assertEquals(listOf("snap"), styled { it.fontFamily == FontFamily.Monospace })
        val link = said.getLinkAnnotations(0, said.length).single()
        assertEquals("the guide", said.text.substring(link.start, link.end))
        (link.item as LinkAnnotation.Clickable).let { it.linkInteractionListener?.onClick(it) }
        assertEquals(listOf("https://example.com/guide"), went)
    }

    @Test
    fun onlyAWebPageOpens() {
        for (address in listOf("javascript:alert(1)", "file:///sdcard/x", "content://x/y", "https://", "intent://x")) {
            assertFalse(address, isWebPage(address))
            assertTrue(address, readmeWords(listOf(ReadmeRun("x", link = address)), Color.Blue, Color.Gray) {}.getLinkAnnotations(0, 1).isEmpty())
            openWebPage(compose.activity, address)
            assertNull(address, opened())
        }
        openWebPage(compose.activity, "http://example.com/a")
        assertEquals("http://example.com/a", opened())
    }

    @Test
    fun drawn() {
        val out = System.getenv("PROCRAFT_DUMP") ?: return
        val shot = Bitmap.createBitmap(1600, 1000, Bitmap.Config.ARGB_8888).let { picture ->
            val canvas = Canvas(picture)
            canvas.drawColor(0xFFF4F1EA.toInt())
            val paint = android.graphics.Paint().apply { color = 0xFF3C78D8.toInt(); strokeWidth = 4f }
            for (x in 0..1600 step 100) canvas.drawLine(x.toFloat(), 0f, x.toFloat(), 1000f, paint)
            for (y in 0..1000 step 100) canvas.drawLine(0f, y.toFloat(), 1600f, y.toFloat(), paint)
            ByteArrayOutputStream().also { picture.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
        }
        val pictures = pictures { shot }
        var shown by mutableStateOf(page())
        compose.setContent {
            Column(Modifier.width(460.dp).background(Pc.PopoverFill).padding(20.dp)) { StorePage(shown, false, pictures, storePageInks(), {}, {}) }
        }
        File(out).mkdirs()
        for (light in listOf(false, true)) for ((name, page) in listOf("listed" to page(), "installed" to page("1.0.25"), "update" to page("1.0.0", update = true))) {
            compose.runOnUiThread { Pc.light = light; shown = page }
            compose.waitForIdle()
            val view = compose.activity.window.decorView
            val drawn = Bitmap.createBitmap(920, view.height, Bitmap.Config.ARGB_8888)
            compose.runOnUiThread { view.draw(Canvas(drawn)) }
            File(out, "tablet-$name-${if (light) "light" else "dark"}.png").outputStream().use { drawn.compress(Bitmap.CompressFormat.PNG, 100, it) }
        }
        compose.runOnUiThread { Pc.light = false }
    }
}
