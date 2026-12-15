package io.github.artcraftandroid.procraft.ui

import android.app.Application
import android.view.View
import android.view.ViewGroup
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebView
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.unit.dp
import io.github.artcraftandroid.procraft.core.WebAnswer
import io.github.artcraftandroid.procraft.core.WebPanel
import io.github.artcraftandroid.procraft.tr
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows
import org.robolectric.annotation.Config

/**
 * A web panel's WebView whose renderer goes (it crashed, or the system took it back for memory) took the whole app with
 * it: the client didn't handle it. Now the WebView is let go and destroyed, the panel says the page stopped, and the app
 * keeps running; another page gets a WebView of its own.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = Application::class)
class WebPanelGoneTest {
    private val compose = createAndroidComposeRule<ComponentActivity>()

    @get:Rule
    val rules: RuleChain = RuleChain.outerRule(ActivityKnown()).around(compose)

    /** A page's host that lets it reach nothing. */
    private class Host : WebPanelHost {
        override fun request(url: String): WebAnswer = WebAnswer.Blocked

        override fun navigates(url: String) = false

        override fun loading() {}

        override fun loaded(): List<String> = emptyList()

        override fun message(text: String) {}

        override var runs: ((List<String>) -> Unit)? = null
    }

    private val notes = WebPanel(
        plugin = "notes", id = "main", title = "Notes", width = 320f, height = 240f, originHost = "notes.invalid", page = "index.html",
        pageUrl = "https://notes.invalid/index.html", policy = "default-src 'self'", bridge = "window.craft = {};",
    )

    private val stopped = tr("This page stopped. Close the panel and open it again.")

    /** How the renderer went: crashed, or ended by the system. */
    private fun gone(crashed: Boolean) = object : RenderProcessGoneDetail() {
        override fun didCrash() = crashed

        override fun rendererPriorityAtExit() = 0
    }

    private fun webViews(v: View = compose.activity.window.decorView): List<WebView> = when (v) {
        is WebView -> listOf(v)
        is ViewGroup -> (0 until v.childCount).flatMap { webViews(v.getChildAt(it)) }
        else -> emptyList()
    }

    @Test
    fun aPageWhoseRendererCrashesIsLetGoAndShownStoppedAndTheAppKeepsRunning() {
        val host = Host()
        compose.setContent { WebPanelPage(host, notes, 320.dp, 240.dp) }
        compose.waitForIdle()
        val view = webViews().single()
        assertEquals("https://notes.invalid/index.html", Shadows.shadowOf(view).lastLoadedUrl)
        // the plugin's posts reach the page while it is there
        compose.runOnUiThread { host.runs?.invoke(listOf("craft.got(1);")) }
        assertEquals("craft.got(1);", Shadows.shadowOf(view).lastEvaluatedJavascript)
        // its renderer crashes: handled, so the app isn't taken down with it
        val handled = compose.runOnUiThread { Shadows.shadowOf(view).webViewClient.onRenderProcessGone(view, gone(crashed = true)) }
        assertTrue(handled)
        compose.waitForIdle()
        // the WebView is out of the panel and destroyed; the panel says the page stopped
        assertTrue(webViews().isEmpty())
        assertTrue(Shadows.shadowOf(view).wasDestroyCalled())
        compose.onNodeWithText(stopped).assertExists()
        // the plugin's posts go nowhere now, not to the WebView that went
        compose.runOnUiThread { host.runs?.invoke(listOf("craft.got(2);")) }
        assertEquals("craft.got(1);", Shadows.shadowOf(view).lastEvaluatedJavascript)
    }

    @Test
    fun aRendererTheSystemEndedIsHandledTooAndAnotherPageGetsAWebViewOfItsOwn() {
        val host = Host()
        var shown by mutableStateOf(notes)
        compose.setContent { WebPanelPage(host, shown, 320.dp, 240.dp) }
        compose.waitForIdle()
        val first = webViews().single()
        val handled = compose.runOnUiThread { Shadows.shadowOf(first).webViewClient.onRenderProcessGone(first, gone(crashed = false)) }
        assertTrue(handled)
        compose.waitForIdle()
        assertTrue(webViews().isEmpty())
        compose.onNodeWithText(stopped).assertExists()
        // another page of the plugin's (as the panel shown again): a new WebView loading it, not the stopped one
        compose.runOnUiThread { shown = notes.copy(page = "more.html", pageUrl = "https://notes.invalid/more.html") }
        compose.waitForIdle()
        val second = webViews().single()
        assertNotSame(first, second)
        assertEquals("https://notes.invalid/more.html", Shadows.shadowOf(second).lastLoadedUrl)
        compose.onNodeWithText(stopped).assertDoesNotExist()
    }
}
