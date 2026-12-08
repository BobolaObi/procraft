import SwiftUI
import WebKit

/// A panel of a plugin's own page, while it shows: floating under the bar at the right as its panels
/// of rows do, its title and Done, then the page in a WKWebView. The page is served under a scheme of
/// our own (WKWebView can't serve https itself), every request of it answered by the core (its
/// assets or nothing); the internet it was let reach is made by the web view, held to those domains
/// by the page's policy. It goes only to its own pages; `craft.post` reaches the plugin and the
/// plugin's posts reach the page.
struct WebPanelView: View {
    let model: CanvasModel
    let panel: WebPanel
    let screen: CGSize

    /// As big as it asked, kept to the screen.
    private var shown: CGSize {
        CGSize(
            width: max(1, min(CGFloat(panel.width), screen.width - 24 - 20)),
            height: max(1, min(CGFloat(panel.height), screen.height - Pc.barShown - 24 - 52 - 10))
        )
    }

    var body: some View {
        Popover(width: shown.width + 20, arrowX: 0, side: .none) {
            HStack(spacing: 0) {
                Text(verbatim: panel.title)
                    .font(.system(size: 22, weight: .bold))
                    .foregroundStyle(Pc.panelTitle)
                    .lineLimit(1)
                Spacer(minLength: 0)
                Text(verbatim: "Done")
                    .font(.system(size: 17))
                    .foregroundStyle(Pc.accent)
                    .lineLimit(1)
                    .contentShape(Rectangle())
                    .onTapGesture { model.closePluginPanel() }
            }
            .padding(.horizontal, 24)
            .padding(.top, 12)
            .frame(height: 52)
            // a new page (another plugin's, panel or file) gets a web view of its own, and so does a
            // new policy (the network let or taken back), the page loading again under it
            PanelPage(panel: panel)
                .id([panel.plugin, panel.id, panel.page, panel.policy])
                .frame(width: shown.width, height: shown.height)
                .padding(10)
        }
    }
}

/// The scheme a plugin's pages are served under here (the core's `WEB_PANEL_SCHEME`).
private let pageScheme = "craft-plugin"

/// The web panel's page in a WKWebView.
private struct PanelPage: UIViewRepresentable {
    let panel: WebPanel

    func makeCoordinator() -> PageCoordinator { PageCoordinator() }

    func makeUIView(context: Context) -> WKWebView {
        let coordinator = context.coordinator
        let configuration = WKWebViewConfiguration()
        configuration.setURLSchemeHandler(coordinator, forURLScheme: pageScheme)
        // nothing kept between pages beyond the app's run
        configuration.websiteDataStore = .nonPersistent()
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
        let content = WKUserContentController()
        content.addUserScript(WKUserScript(source: panel.bridge, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        content.add(WeakHandler(coordinator), name: "craft")
        configuration.userContentController = content
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.navigationDelegate = coordinator
        view.isOpaque = false
        coordinator.view = view
        PluginsModel.shared.webPanelPage = view
        // its https address under our scheme
        if let url = URL(string: pageScheme + panel.pageUrl.dropFirst("https".count)) {
            view.load(URLRequest(url: url))
        }
        return view
    }

    func updateUIView(_ view: WKWebView, context: Context) {}

    static func dismantleUIView(_ view: WKWebView, coordinator: PageCoordinator) {
        view.stopLoading()
        view.configuration.userContentController.removeScriptMessageHandler(forName: "craft")
        if PluginsModel.shared.webPanelPage === view {
            PluginsModel.shared.webPanelPage = nil
        }
    }
}

/// Answers the page's requests and navigation through the core, and its posts.
@MainActor
final class PageCoordinator: NSObject, WKURLSchemeHandler, WKNavigationDelegate, WKScriptMessageHandler {
    weak var view: WKWebView?

    func webView(_ webView: WKWebView, start task: WKURLSchemeTask) {
        guard let url = task.request.url else {
            task.didFailWithError(URLError(.badURL))
            return
        }
        let answer = PluginsModel.shared.webPanelRequest(url.absoluteString)
        let status: Int
        var headers: [String: String] = [:]
        var body = Data()
        switch answer {
        case let .asset(bytes, mime, policy):
            status = 200
            headers = ["Content-Type": mime, "Content-Security-Policy": policy]
            body = bytes
        case .missing:
            status = 404
        case .blocked, .network:
            // (the internet never comes this way: only its own scheme does)
            status = 403
        }
        guard let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: "HTTP/1.1", headerFields: headers) else {
            task.didFailWithError(URLError(.cannotParseResponse))
            return
        }
        task.didReceive(response)
        task.didReceive(body)
        task.didFinish()
    }

    func webView(_ webView: WKWebView, stop task: WKURLSchemeTask) {}

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction, decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        let address = action.request.url?.absoluteString ?? ""
        decisionHandler(PluginsModel.shared.webPanelNavigates(address) ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation!) {
        PluginsModel.shared.webPanelLoading()
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        for script in PluginsModel.shared.webPanelLoaded() {
            webView.evaluateJavaScript(script)
        }
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        guard let text = message.body as? String else { return }
        PluginsModel.shared.webPanelMessage(text)
    }
}

/// The page's message handler held weakly (the content controller keeps its handlers strongly).
@MainActor
private final class WeakHandler: NSObject, WKScriptMessageHandler {
    weak var handler: WKScriptMessageHandler?

    init(_ handler: WKScriptMessageHandler) {
        self.handler = handler
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        handler?.userContentController(controller, didReceive: message)
    }
}
