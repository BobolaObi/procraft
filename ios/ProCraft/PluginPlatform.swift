import Foundation

/// What version 2 plugins ask of the iPad (crates/core plugins/v2.rs): a wake when one changed
/// something the interface shows (called from a plugin's thread: it hops to the main thread
/// itself), its HTTP requests, made whole on the plugin's request thread, and the system's folder
/// picker, whose folder (kept as a bookmark) or Cancel always comes back to the plugin. The file
/// picker comes later.
final class IosPluginPlatform: PluginPlatform, @unchecked Sendable {
    /// The session plugins' requests go through: it follows no redirect (a redirect comes back as
    /// it was answered, and the core follows it only to an address the plugin may reach).
    private static let session = URLSession(configuration: .default, delegate: NoRedirects(), delegateQueue: nil)

    func wake() {
        DispatchQueue.main.async {
            PluginsModel.shared.woke()
        }
    }

    func fetch(request: PluginRequest) -> PluginResponse {
        guard let url = URL(string: request.url) else {
            return PluginResponse(status: 0, headers: [], body: Data(), error: "not an address")
        }
        var asked = URLRequest(url: url, timeoutInterval: 30)
        asked.httpMethod = request.method
        for header in request.headers {
            asked.setValue(header.value, forHTTPHeaderField: header.name)
        }
        if !request.body.isEmpty {
            asked.httpBody = request.body
        }
        let done = DispatchSemaphore(value: 0)
        var answer = PluginResponse(status: 0, headers: [], body: Data(), error: "no answer")
        let task = Self.session.dataTask(with: asked) { data, response, error in
            if let error {
                answer = PluginResponse(status: 0, headers: [], body: Data(), error: error.localizedDescription)
            } else if let http = response as? HTTPURLResponse {
                let headers = http.allHeaderFields.compactMap { name, value -> PluginHeader? in
                    guard let name = name as? String else { return nil }
                    return PluginHeader(name: name, value: "\(value)")
                }
                answer = PluginResponse(status: UInt16(clamping: http.statusCode), headers: headers, body: data ?? Data(), error: nil)
            }
            done.signal()
        }
        task.resume()
        done.wait()
        return answer
    }

    func pickFile(plugin: String, request: UInt64, pick: PluginPick) -> Bool {
        false
    }

    func saveFile(plugin: String, request: UInt64, path: String, name: String) -> Bool {
        false
    }

    func pickFolder(plugin: String, request: UInt64) -> Bool {
        DispatchQueue.main.async {
            PluginsModel.shared.askFolder(plugin: plugin, request: request)
        }
        return true
    }
}

/// Hands every redirect back unfollowed, its answer the request's.
private final class NoRedirects: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest
    ) async -> URLRequest? {
        nil
    }
}
