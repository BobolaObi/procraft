package io.github.artcraftandroid.procraft.ui

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import io.github.artcraftandroid.procraft.core.WebAnswer
import io.github.artcraftandroid.procraft.core.WebPanel
import java.io.ByteArrayInputStream

/**
 * What a web panel's page reaches, through the core: the answer to each request it makes (its assets, the internet
 * it was let reach, or nothing), where it may go (only its own pages), its loading, what its `craft.post` sends, and
 * the scripts its plugin's posts become ([runs], set while its WebView is there). Each interface gives one.
 */
interface WebPanelHost {
    /** How the page's request for [url] is answered (any thread). */
    fun request(url: String): WebAnswer

    /** Whether the page may go to [url]. */
    fun navigates(url: String): Boolean

    /** The page started loading: its plugin's posts wait for it. */
    fun loading()

    /** The page loaded: the scripts handing it what waited, to run now. */
    fun loaded(): List<String>

    /** The page posted [text] (any thread). */
    fun message(text: String)

    /** Runs scripts in the page, while its WebView is there. */
    var runs: ((List<String>) -> Unit)?
}

/**
 * A panel of a plugin's own page ([panel]) in a WebView, [width] by [height] (as it asks, unless the room is less).
 * Every request the page makes is answered through [host] (its assets, the internet it was let reach, or nothing);
 * it goes only to its own pages; `craft.post` reaches the plugin and the plugin's posts reach the page. A new page
 * (another plugin's, panel or file) gets a WebView of its own, and so does a new policy (the network let or taken
 * back), the page loading again under it. Both interfaces show it: the Full one floating, Pocket in a sheet.
 */
@Composable
fun WebPanelPage(host: WebPanelHost, panel: WebPanel, width: Dp = panel.width.dp, height: Dp = panel.height.dp) {
    key(panel.plugin, panel.id, panel.page, panel.policy) { PanelPage(host, panel, width, height) }
}

/** The web panel's page in a WebView, its requests, navigation and messages through [host]. */
@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun PanelPage(host: WebPanelHost, panel: WebPanel, width: Dp, height: Dp) {
    val page = remember { ShownPage() }
    DisposableEffect(page) {
        val runs: (List<String>) -> Unit = { scripts -> page.view?.let { view -> scripts.forEach { view.evaluateJavascript(it, null) } } }
        host.runs = runs
        onDispose { if (host.runs === runs) host.runs = null }
    }
    AndroidView(
        factory = { context ->
            WebView(context).apply {
                settings.javaScriptEnabled = true
                settings.allowFileAccess = false
                settings.allowContentAccess = false
                settings.setSupportMultipleWindows(false)
                settings.javaScriptCanOpenWindowsAutomatically = false
                settings.setGeolocationEnabled(false)
                settings.safeBrowsingEnabled = true
                addJavascriptInterface(PageBridge(host), "CraftBridge")
                // the bridge before the page's own scripts, only on its origin
                var early = false
                if (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
                    WebViewCompat.addDocumentStartJavaScript(this, panel.bridge, setOf("https://${panel.originHost}"))
                    early = true
                }
                webViewClient = PanelClient(host, panel.bridge.takeUnless { early })
                page.view = this
                loadUrl(panel.pageUrl)
            }
        },
        onRelease = { view ->
            if (page.view === view) page.view = null
            view.stopLoading()
            view.destroy()
        },
        modifier = Modifier.size(width, height),
    )
}

/** The WebView the page shows in, while it is there. */
private class ShownPage {
    var view: WebView? = null
}

/** `window.CraftBridge`: what the page's `craft.post` sends (on WebView's own thread). */
private class PageBridge(private val host: WebPanelHost) {
    @JavascriptInterface
    fun post(text: String) = host.message(text)
}

/** The web panel's page's requests answered by the core, and where it may go. */
private class PanelClient(private val host: WebPanelHost, private val bridge: String?) : WebViewClient() {
    override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? =
        when (val answer = host.request(request.url.toString())) {
            is WebAnswer.Asset -> {
                val (type, charset) = answer.mime.split("; charset=").let { it[0] to it.getOrNull(1) }
                WebResourceResponse(type, charset, 200, "OK", mapOf("Content-Security-Policy" to answer.policy), ByteArrayInputStream(answer.bytes))
            }
            // the web view makes it itself, its policy holding it to the domains let
            WebAnswer.Network -> null
            WebAnswer.Missing -> empty(404, "Not Found")
            WebAnswer.Blocked -> empty(403, "Forbidden")
        }

    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean =
        !host.navigates(request.url.toString())

    override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
        host.loading()
        // (where the bridge can't run before the page's scripts: as early as it can)
        bridge?.let { view.evaluateJavascript(it, null) }
    }

    override fun onPageFinished(view: WebView, url: String?) {
        host.loaded().forEach { view.evaluateJavascript(it, null) }
    }

    private fun empty(code: Int, reason: String) =
        WebResourceResponse("text/plain", "utf-8", code, reason, emptyMap(), ByteArrayInputStream(ByteArray(0)))
}
