package io.github.artcraftandroid.procraft.ui

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import androidx.activity.ComponentActivity
import androidx.compose.foundation.layout.width
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.canvas.StorePicture
import io.github.artcraftandroid.procraft.canvas.StorePictureSize
import io.github.artcraftandroid.procraft.canvas.StorePictures
import io.github.artcraftandroid.procraft.canvas.storePicture
import io.github.artcraftandroid.procraft.canvas.storeSample
import io.github.artcraftandroid.procraft.core.ReadmeBlock
import io.github.artcraftandroid.procraft.core.ReadmeRun
import io.github.artcraftandroid.procraft.forgetLanguage
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.ByteArrayOutputStream

/**
 * The plugin store's pictures: read once each, gone as their page is left, what can't be had asked for again only
 * when it is opened anew; no larger than their place; on a plugin's page with their captions, over the window once
 * tapped, and one that can't be had not there.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class, qualifiers = "w800dp-h1000dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class StorePicturesTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    @Before
    fun english() = forgetLanguage()

    private fun png(width: Int, height: Int): ByteArray {
        val picture = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(picture)
        canvas.drawColor(0xFF2C2C2E.toInt())
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        paint.color = 0xFFFAFAF8.toInt()
        canvas.drawRect(width * 0.1f, height * 0.12f, width * 0.9f, height * 0.88f, paint)
        paint.color = 0xFF0A84FF.toInt()
        for (i in 0 until 8) canvas.drawCircle(width * (0.2f + 0.085f * i), height * (0.5f + 0.2f * kotlin.math.sin(i.toFloat())), height * 0.06f, paint)
        return ByteArrayOutputStream().also { picture.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    private val shot by lazy { png(1600, 1000) }
    private val asked = mutableListOf<String>()

    private fun pictures(read: (String) -> ByteArray?) =
        StorePictures(CoroutineScope(Dispatchers.Unconfined), Dispatchers.Unconfined, read = { asked += it; read(it) })

    @Test
    fun eachPictureIsReadOnceAndAPageSGoAsItIsLeft() {
        val p = pictures { if (it == "gone") null else shot }
        assertEquals(StorePicture.Coming, p.at("a", StorePictureSize.PAGE))
        assertTrue(asked.isEmpty())
        repeat(2) { p.want("a", StorePictureSize.PAGE) }
        repeat(2) { p.want("gone", StorePictureSize.PAGE) }
        assertEquals(listOf("a", "gone"), asked)
        assertEquals(1600, (p.at("a", StorePictureSize.PAGE) as StorePicture.Here).image.width)
        assertEquals(StorePicture.Missing, p.at("gone", StorePictureSize.PAGE))
        p.open("a")
        assertEquals("a", p.opened)
        p.leavePage()
        assertNull(p.opened)
        for (size in StorePictureSize.entries) assertEquals(StorePicture.Coming, p.at("a", size))
        // the page opened again: what couldn't be had is asked for anew
        asked.clear()
        p.want("gone", StorePictureSize.PAGE)
        assertEquals(listOf("gone"), asked)
    }

    @Test
    fun aPictureStillOnItsWayWhenItsPageIsLeftIsNotKept() {
        val came = CompletableDeferred<Unit>()
        val io = Dispatchers.Default
        val p = StorePictures(CoroutineScope(Dispatchers.Unconfined), io, read = { runBlocking { came.await() }; shot }, decode = { bytes, side -> storePicture(bytes, side) })
        p.want("a", StorePictureSize.PAGE)
        p.leavePage()
        p.want("b", StorePictureSize.PAGE)
        came.complete(Unit)
        val until = System.currentTimeMillis() + 30_000
        while (p.at("b", StorePictureSize.PAGE) == StorePicture.Coming && System.currentTimeMillis() < until) Thread.sleep(5)
        assertTrue(p.at("b", StorePictureSize.PAGE) is StorePicture.Here)
        assertEquals(StorePicture.Coming, p.at("a", StorePictureSize.PAGE))
    }

    @Test
    fun aPictureReadsNoLargerThanItsPlaceAndWhatIsNotOneReadsAsNone() {
        assertEquals(listOf(1, 1, 2, 4), listOf(storeSample(1600, 1000, 1600), storeSample(3199, 10, 1600), storeSample(3200, 10, 1600), storeSample(10, 4096, 1000)))
        val small = storePicture(shot, 480)
        assertEquals(480 to 300, small?.width to small?.height)
        assertEquals(1600, storePicture(shot, 3072)?.width)
        assertEquals(1, storePicture(png(2000, 1), 480)?.height)
        assertNull(storePicture(png(4097, 1), 480))
        assertNull(storePicture("<svg/>".toByteArray(), 480))
        assertNull(storePicture(ByteArray(0), 480))
    }

    private val readme = listOf(
        ReadmeBlock.Heading(1u.toUByte(), listOf(ReadmeRun("Tools"))),
        ReadmeBlock.Paragraph(listOf(ReadmeRun("More tools, on a panel of their own."))),
        ReadmeBlock.Picture("The panel, open beside the canvas", "shot"),
        ReadmeBlock.Picture("Not there", "gone"),
        ReadmeBlock.Paragraph(listOf(ReadmeRun("Tap one to choose it."))),
    )

    @Test
    fun aPageShowsItsPicturesWithTheirCaptionsAndOneTappedOverTheWindow() {
        val p = pictures { if (it == "shot") shot else null }
        compose.setContent {
            ReadmeView(readme, Pc.ActionsRow, Pc.TabIdle, Pc.Accent, Pc.ActionsGroup, Modifier.width(420.dp), p)
            StorePictureOver(p)
        }
        compose.waitForIdle()
        compose.onNodeWithText("The panel, open beside the canvas").assertIsDisplayed()
        compose.onNodeWithText("Not there").assertDoesNotExist()
        compose.onNodeWithTag("store-picture-over").assertDoesNotExist()
        compose.onNodeWithContentDescription("The panel, open beside the canvas").performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("store-picture-over").assertIsDisplayed().performClick()
        compose.waitForIdle()
        compose.onNodeWithTag("store-picture-over").assertDoesNotExist()
        assertEquals(listOf("shot", "gone", "shot"), asked)
    }
}
