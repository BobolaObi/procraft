package io.github.artcraftandroid.procraft.ui

import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import io.github.artcraftandroid.procraft.canvas.CanvasViewModel
import io.github.artcraftandroid.procraft.core.WebAnswer
import io.github.artcraftandroid.procraft.core.WebPanel
import java.io.ByteArrayInputStream

/**
 * A panel of a plugin's own page, while it shows: floating under the bar at the right as its panels
 * of rows do, its title and Done, then the page in a WebView. Every request the page makes is
 * answered by the core (its assets, the internet it was let reach, or nothing); it goes only to its
 * own pages; `craft.post` reaches the plugin and the plugin's posts reach the page.
 */
@Composable
fun WebPanelView(vm: CanvasViewModel, modifier: Modifier = Modifier) {
    val panel = vm.webPanel ?: return
    Popover(panel.width.dp + 20.dp, 0.dp, modifier, side = ArrowSide.NONE) {
        Box {
            // touches on the panel around the page go nowhere else; the page's own reach the WebView
            // (a parent consuming them would take them from it)
            Box(Modifier.matchParentSize().pointerInput(Unit) { awaitEachGesture { awaitFirstDown().consume() } })
            Column {
                Row(Modifier.fillMaxWidth().height(52.dp).padding(start = 24.dp, end = 24.dp, top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(panel.title, color = Pc.PanelTitle, fontSize = 22.sp, fontWeight = FontWeight.Bold, maxLines = 1, modifier = Modifier.weight(1f))
                    Text("Done", color = Pc.Accent, fontSize = 17.sp, maxLines = 1, modifier = Modifier.clickable { vm.closePluginPanel() })
                }
                Box(Modifier.padding(10.dp)) {
                    // a new page (another plugin's, panel or file) gets a WebView of its own, and so does
                    // a new policy (the network let or taken back), the page loading again under it
                    key(panel.plugin, panel.id, panel.page, panel.policy) { PanelPage(vm, panel) }
                }
            }
        }
    }
}

/** The web panel's page in a WebView, its requests, navigation and messages through [vm]. */
@SuppressLint("SetJavaScriptEnabled")
@Composable
private fun PanelPage(vm: CanvasViewModel, panel: WebPanel) {
    val page = remember { ShownPage() }
    DisposableEffect(page) {
        val runs: (List<String>) -> Unit = { scripts -> page.view?.let { view -> scripts.forEach { view.evaluateJavascript(it, null) } } }
        vm.webPanelRuns = runs
        onDispose { if (vm.webPanelRuns === runs) vm.webPanelRuns = null }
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
                addJavascriptInterface(PageBridge(vm), "CraftBridge")
                // the bridge before the page's own scripts, only on its origin
                var early = false
                if (WebViewFeature.isFeatureSupported(WebViewFeature.DOCUMENT_START_SCRIPT)) {
                    WebViewCompat.addDocumentStartJavaScript(this, panel.bridge, setOf("https://${panel.originHost}"))
                    early = true
                }
                webViewClient = PanelClient(vm, panel.bridge.takeUnless { early })
                page.view = this
                loadUrl(panel.pageUrl)
            }
        },
        onRelease = { view ->
            if (page.view === view) page.view = null
            view.stopLoading()
            view.destroy()
        },
        modifier = Modifier.size(panel.width.dp, panel.height.dp),
    )
}

/** The WebView the page shows in, while it is there. */
private class ShownPage {
    var view: WebView? = null
}

/** `window.CraftBridge`: what the page's `craft.post` sends (on WebView's own thread). */
private class PageBridge(private val vm: CanvasViewModel) {
    @JavascriptInterface
    fun post(text: String) = vm.webPanelMessage(text)
}

/** The web panel's page's requests answered by the core, and where it may go. */
private class PanelClient(private val vm: CanvasViewModel, private val bridge: String?) : WebViewClient() {
    override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse? =
        when (val answer = vm.webPanelRequest(request.url.toString())) {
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
        !vm.webPanelNavigates(request.url.toString())

    override fun onPageStarted(view: WebView, url: String?, favicon: Bitmap?) {
        vm.webPanelLoading()
        // (where the bridge can't run before the page's scripts: as early as it can)
        bridge?.let { view.evaluateJavascript(it, null) }
    }

    override fun onPageFinished(view: WebView, url: String?) {
        vm.webPanelLoaded().forEach { view.evaluateJavascript(it, null) }
    }

    private fun empty(code: Int, reason: String) =
        WebResourceResponse("text/plain", "utf-8", code, reason, emptyMap(), ByteArrayInputStream(ByteArray(0)))
}
