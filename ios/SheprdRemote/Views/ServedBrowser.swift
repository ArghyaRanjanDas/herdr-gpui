import SheprdRemoteCore
import SwiftUI
import WebKit

/// A browser tab of the desktop, on one computer.
struct BrowserKey: Codable, Hashable, Sendable {
    let device: String
    let tab: String
}

/// A browser tab as a workspace lists it: a globe for a web page, a page
/// for a file, its title, then the page's host or the file's name.
struct BrowserRowLabel: View {
    var browser: Home.Browser

    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: browser.kind == .file ? "doc.richtext" : "globe").font(.system(size: 14, weight: .semibold))
                .frame(width: 28, height: 28).background(.fill.secondary, in: .rect(cornerRadius: 28 * 0.28))
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: browser.title.isEmpty ? (browser.subtitle ?? "") : browser.title).lineLimit(1)
                if let subtitle = browser.subtitle {
                    Text(verbatim: subtitle).font(.subheadline).foregroundStyle(.secondary)
                        .lineLimit(1).truncationMode(.middle)
                }
            }
        }
    }
}

/// A browser tab the computer serves: a local file or a localhost page,
/// shown on the phone through the computer. Links to other sites open
/// where Settings says, over this screen.
struct ServedBrowserScreen: View {
    let key: BrowserKey
    let title: String

    var body: some View {
        ServedPage(key: key, title: title).browsesLinks()
    }
}

private struct ServedPage: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL
    let key: BrowserKey
    let title: String
    @State private var page: WebPage?
    @State private var opener = ServedOpener()
    /// Why the last load the screen started failed, until another starts.
    @State private var failure: Error?

    /// The tab as its computer lists it now; `nil` once it is closed there.
    private var listed: Home.Browser? {
        model.fleet.machines.first { $0.id == key.device }?.home?.workspaces
            .lazy.flatMap(\.browserTabs).first { $0.tab == key.tab }
    }

    var body: some View {
        Group {
            if let page {
                WebView(page)
                    .overlay(alignment: .top) {
                        ProgressView(value: page.estimatedProgress)
                            .progressViewStyle(.linear)
                            .opacity(page.isLoading ? 1 : 0)
                            .animation(.easeOut, value: page.isLoading)
                    }
                    .overlay { failureView }
            } else if listed?.start == nil {
                ContentUnavailableView("This tab is gone", systemImage: "globe.badge.chevron.backward",
                                       description: Text("It was closed in Sheprd, or its computer is not connected."))
            } else {
                ProgressView()
            }
        }
        .navigationTitle(pageTitle)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { toolbar }
        .task(id: key) { open() }
    }

    private var pageTitle: String {
        if let title = page?.title, !title.isEmpty { return title }
        return listed?.title ?? title
    }

    @ViewBuilder private var failureView: some View {
        if let failure {
            ContentUnavailableView {
                Label("Can't Open This Page", systemImage: "wifi.exclamationmark")
            } description: {
                Text(failure.localizedDescription)
            } actions: {
                Button("Try Again") { if let page { follow(page.reload()) } }.buttonStyle(.borderedProminent)
            }
            .background(.background)
        }
    }

    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        if let page {
            ToolbarItemGroup(placement: .primaryAction) {
                if let back = page.backForwardList.backList.last {
                    Button("Back", systemImage: "chevron.backward") { follow(page.load(back)) }
                }
                if page.isLoading {
                    Button("Stop", systemImage: "xmark") { page.stopLoading() }
                } else {
                    Button("Reload", systemImage: "arrow.clockwise") { follow(page.reload()) }
                }
            }
        }
    }

    /// Makes the page, its requests going to the computer, and loads the
    /// tab's start; once, as it keeps its history.
    private func open() {
        guard page == nil, let listed, let start = listed.start,
              let url = BrowserTabURL.page(tab: key.tab, start: start),
              let scheme = URLScheme(BrowserTabURL.scheme) else { return }
        var configuration = WebPage.Configuration()
        configuration.websiteDataStore = .nonPersistent()
        configuration.urlSchemeHandlers[scheme] = TabSchemeHandler(device: key.device, fleet: model.fleet, tab: key.tab)
        let host = BrowserTabURL.host(of: key.tab)
        let proxied = listed.kind == .web ? listed.url.flatMap(URL.init(string:)) : nil
        let made = WebPage(configuration: configuration, navigationDecider: ServedDecider(opener: opener, host: host, proxied: proxied))
        opener.page = made
        opener.outside = { openURL($0) }
        page = made
        follow(made.load(URLRequest(url: url)))
    }

    /// Watches a load the screen started, so a page that cannot be had
    /// says why instead of staying blank.
    private func follow(_ events: some AsyncSequence<WebPage.NavigationEvent, any Error>) {
        failure = nil
        Task {
            do {
                for try await _ in events {}
            } catch {
                let cause = if case let WebPage.NavigationError.failedProvisionalNavigation(inner) = error { inner } else { error }
                if BrowserNavigation.reports(cause as NSError) { failure = cause }
            }
        }
    }
}

/// How the decider reaches the page it decides for, which is made after
/// it, and the link opening of the screen showing it.
@MainActor
private final class ServedOpener {
    weak var page: WebPage?
    var outside: ((URL) -> Void)?
}

private struct ServedDecider: WebPage.NavigationDeciding {
    let opener: ServedOpener
    let host: String
    let proxied: URL?

    func decidePolicy(for action: WebPage.NavigationAction, preferences: inout WebPage.NavigationPreferences) async -> WKNavigationActionPolicy {
        let mainFrame = action.target?.isMainFrame ?? true
        switch ServedNavigation.decide(action.request.url, host: host, proxied: proxied, mainFrame: mainFrame, newWindow: action.target == nil) {
        case .allow:
            return .allow
        case let .loadHere(url):
            _ = opener.page?.load(URLRequest(url: url))
            return .cancel
        case let .openOutside(url):
            opener.outside?(url)
            return .cancel
        case .refuse:
            return .cancel
        }
    }
}

/// Answers the page's `sheprd-tab` requests from the computer: each goes
/// to `/api/v2/browser/{tab}/page…` with the phone's bearer, over the
/// pinned session its link uses (a relay's too), and the answer streams
/// back. Only content headers go along (`BrowserTabURL.forwardedHeaders`).
/// Bound to one tab: a page can never load another tab's files, which
/// would carry them into its own origin.
private struct TabSchemeHandler: URLSchemeHandler {
    let device: String
    let fleet: Fleet
    let tab: String

    /// Redirects followed for a subresource before giving up.
    private static let maxHops = 5
    private static let chunk = 64 << 10

    func reply(for request: URLRequest) -> AsyncThrowingStream<URLSchemeTaskResult, any Error> {
        AsyncThrowingStream { continuation in
            let task = Task {
                do {
                    try await serve(request, hops: 0, into: continuation)
                    continuation.finish()
                } catch {
                    continuation.finish(throwing: error)
                }
            }
            continuation.onTermination = { _ in task.cancel() }
        }
    }

    private func serve(_ request: URLRequest, hops: Int, into continuation: AsyncThrowingStream<URLSchemeTaskResult, any Error>.Continuation) async throws {
        guard let url = request.url, let path = BrowserTabURL.computerPath(for: url, in: tab) else { throw URLError(.unsupportedURL) }
        let headers = BrowserTabURL.forwarded(request.allHTTPHeaderFields ?? [:])
        let method = request.httpMethod ?? "GET"
        let body = request.httpBody ?? request.httpBodyStream.map(Self.read)
        // A page a 307 or 308 moved shows at the address WebKit asked for,
        // which a handler cannot change, so its relative links get the
        // address it moved to as their base.
        let moved = hops > 0 && (request.value(forHTTPHeaderField: "Accept") ?? "").contains("text/html")
        let redirect: (url: URL, keepsMethod: Bool)? = try await fleet.call(device) { client, token in
            let (bytes, response) = try await client.browserPage(path, method: method, headers: headers, body: body, bearer: token)
            if (300..<400).contains(response.statusCode), let location = response.value(forHTTPHeaderField: "Location") {
                return (BrowserTabURL.redirect(location, from: url) ?? url,
                        BrowserTabURL.redirectKeepsMethod(response.statusCode))
            }
            let fields = BrowserTabURL.responseHeaders(response.allHeaderFields.reduce(into: [:]) { fields, field in
                if let name = field.key as? String, let value = field.value as? String { fields[name] = value }
            })
            guard let answer = HTTPURLResponse(url: url, statusCode: response.statusCode, httpVersion: "HTTP/1.1", headerFields: fields) else {
                throw URLError(.badServerResponse)
            }
            continuation.yield(.response(answer))
            // A moved page's opening gets its base, then the rest streams.
            var opening = moved && (fields["Content-Type"] ?? "").lowercased().contains("text/html")
            var buffer = Data()
            buffer.reserveCapacity(Self.chunk)
            for try await byte in bytes {
                buffer.append(byte)
                if opening, buffer.count >= BrowserTabURL.baseWindow {
                    buffer = BrowserTabURL.withBase(buffer, base: url)
                    opening = false
                }
                if !opening, buffer.count >= Self.chunk {
                    continuation.yield(.data(buffer))
                    buffer.removeAll(keepingCapacity: true)
                }
            }
            if opening { buffer = BrowserTabURL.withBase(buffer, base: url) }
            if !buffer.isEmpty { continuation.yield(.data(buffer)) }
            return nil
        }
        guard let (redirect, keepsMethod) = redirect else { return }
        // A 307 or 308 repeats the request as it was, a form's body
        // included, so it is followed here; the answer shows at the asking
        // address. Any other redirect moves a navigation to the new address
        // itself, so the page's own relative links resolve there, and
        // another site opens outside.
        let repeatsRequest = keepsMethod && method != "GET" && method != "HEAD"
        if !repeatsRequest, (request.value(forHTTPHeaderField: "Accept") ?? "").contains("text/html") {
            guard let answer = HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1",
                                               headerFields: ["Content-Type": "text/html; charset=utf-8", "Cache-Control": "no-store"])
            else { throw URLError(.badServerResponse) }
            continuation.yield(.response(answer))
            continuation.yield(.data(BrowserTabURL.redirectPage(to: redirect)))
            return
        }
        guard hops < Self.maxHops, BrowserTabURL.computerPath(for: redirect, in: tab) != nil else { throw URLError(.redirectToNonExistentLocation) }
        var next = URLRequest(url: redirect)
        next.allHTTPHeaderFields = request.allHTTPHeaderFields
        if keepsMethod {
            next.httpMethod = method
            next.httpBody = body
        }
        try await serve(next, hops: hops + 1, into: continuation)
    }

    /// A body WebKit hands as a stream, as for a large form.
    private static func read(_ stream: InputStream) -> Data {
        var data = Data()
        stream.open()
        defer { stream.close() }
        var buffer = [UInt8](repeating: 0, count: 16 << 10)
        while stream.hasBytesAvailable {
            let count = stream.read(&buffer, maxLength: buffer.count)
            guard count > 0 else { break }
            data.append(buffer, count: count)
        }
        return data
    }
}
