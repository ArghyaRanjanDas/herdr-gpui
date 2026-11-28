import Foundation

extension Home {
    /// A browser tab the desktop has open in a workspace
    /// (`crates/sheprd-remote-control/src/native/model.rs`).
    public struct Browser: Codable, Hashable, Sendable, Identifiable {
        public var tab: String
        public var title: String
        public var kind: Kind
        /// The desktop's address for a web page, shown, or opened as is
        /// when the computer does not serve it; files leave it out.
        public var url: String?
        /// Where the computer serves the tab, a path and query beginning
        /// with `/`: always for a file, for a web page only when the
        /// computer proxies it (a localhost dev server).
        public var start: String?

        public var id: String { tab }

        public init(tab: String, title: String, kind: Kind, url: String? = nil, start: String? = nil) {
            self.tab = tab
            self.title = title
            self.kind = kind
            self.url = url
            self.start = start
        }

        public enum Kind: String, Codable, Hashable, Sendable {
            case file, web, other

            public init(from decoder: Decoder) throws {
                self = Self(rawValue: try decoder.singleValueContainer().decode(String.self)) ?? .other
            }
        }

        /// The computer serves it, so the phone shows it through the computer.
        public var served: Bool { start != nil }

        /// A public page the phone opens itself.
        public var publicURL: URL? {
            guard start == nil, let url, let parsed = URL(string: url),
                  BrowserNavigation.webSchemes.contains(parsed.scheme?.lowercased() ?? "") else { return nil }
            return parsed
        }

        /// What a row says under the title: the page's host, or the file's name.
        public var subtitle: String? {
            if kind == .file, let start {
                let path = start.split(separator: "?", maxSplits: 1).first.map(String.init) ?? start
                let name = path.split(separator: "/").last.map(String.init) ?? path
                return name.removingPercentEncoding ?? name
            }
            guard let url, let parsed = URL(string: url) else { return url }
            guard let host = parsed.host() else { return url }
            return parsed.port.map { "\(host):\($0)" } ?? host
        }
    }
}

/// How the phone addresses a tab the computer serves: each tab is its own
/// origin, `sheprd-tab://<host>/…`, so pages of two tabs share nothing and
/// a page's relative links stay in its tab. The computer serves the same
/// paths under `/api/v2/browser/{tab}/page`.
public enum BrowserTabURL {
    public static let scheme = "sheprd-tab"

    /// The host naming `tab`: its bytes in hex, as a tab id need not be a
    /// valid host name.
    public static func host(of tab: String) -> String {
        "tab-" + tab.utf8.map { String(format: "%02x", $0) }.joined()
    }

    /// The tab a host names, if it names one.
    public static func tab(ofHost host: String) -> String? {
        let lower = host.lowercased()
        guard lower.hasPrefix("tab-") else { return nil }
        let hex = Array(lower.dropFirst(4))
        guard !hex.isEmpty, hex.count.isMultiple(of: 2) else { return nil }
        var bytes: [UInt8] = []
        for index in stride(from: 0, to: hex.count, by: 2) {
            guard let byte = UInt8(String(hex[index...index + 1]), radix: 16) else { return nil }
            bytes.append(byte)
        }
        return String(bytes: bytes, encoding: .utf8)
    }

    /// The page `start` of `tab`, as the viewer loads it.
    public static func page(tab: String, start: String) -> URL? {
        let path = start.hasPrefix("/") ? start : "/" + start
        return URL(string: "\(scheme)://\(host(of: tab))\(path)")
    }

    /// The prefix the computer serves `tab` under.
    public static func prefix(tab: String) -> String {
        let segment = tab.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed.subtracting(CharacterSet(charactersIn: "/"))) ?? tab
        return "/api/v2/browser/\(segment)/page"
    }

    /// The computer's path for a page's request: `nil` for anything but
    /// this scheme.
    public static func computerPath(for url: URL) -> String? {
        guard url.scheme?.lowercased() == scheme, let host = url.host(), let tab = tab(ofHost: host) else { return nil }
        var path = url.path(percentEncoded: true)
        if path.isEmpty { path = "/" }
        if let query = url.query(percentEncoded: true) { path += "?" + query }
        return prefix(tab: tab) + path
    }

    /// The computer's path for a request a viewer bound to `tab` serves:
    /// `nil` for another tab's address, so no page loads another's files.
    public static func computerPath(for url: URL, in tab: String) -> String? {
        guard let host = url.host(), self.tab(ofHost: host) == tab else { return nil }
        return computerPath(for: url)
    }

    /// Where a redirect from the computer leads, read against the page that
    /// asked: a path in the same tab, or another site's address. A
    /// `Location` naming the computer's own prefix maps back into the tab.
    public static func redirect(_ location: String, from asking: URL) -> URL? {
        guard let resolved = URL(string: location, relativeTo: asking)?.absoluteURL else { return nil }
        guard resolved.scheme?.lowercased() == scheme, let host = resolved.host(), let tab = tab(ofHost: host) else {
            return resolved
        }
        let prefix = prefix(tab: tab)
        let path = resolved.path(percentEncoded: true)
        guard path.hasPrefix(prefix) else { return resolved }
        var rest = String(path.dropFirst(prefix.count))
        if !rest.hasPrefix("/") { rest = "/" + rest }
        if let query = resolved.query(percentEncoded: true) { rest += "?" + query }
        if let fragment = resolved.fragment(percentEncoded: true) { rest += "#" + fragment }
        return page(tab: tab, start: rest)
    }

    /// The request headers a page may send on to the computer. Everything
    /// else stays behind: the computer authenticates by the phone's bearer
    /// alone, and its CORS check refuses an `Origin` it does not know.
    public static let forwardedHeaders: Set<String> = [
        "accept", "accept-language", "content-type", "range", "if-range",
        "if-none-match", "if-modified-since", "cache-control",
    ]

    /// The header the page's own `Origin` goes to the computer in: the
    /// computer's API refuses origins it does not serve, and turns the
    /// tab's own into its server's, leaving any other for it to refuse.
    public static let pageOriginHeader = "X-Sheprd-Page-Origin"

    /// What goes to the computer with a page's request: content headers
    /// only, and its origin under `pageOriginHeader`.
    public static func forwarded(_ headers: [String: String]) -> [String: String] {
        var sent = headers.filter { forwardedHeaders.contains($0.key.lowercased()) }
        if let origin = headers.first(where: { $0.key.lowercased() == "origin" })?.value {
            sent[pageOriginHeader] = origin
        }
        return sent
    }

    /// How much of a moved page is read before its first bytes go on:
    /// enough for a `<head>` and its `<base>`, as they come first.
    public static let baseWindow = 4096

    /// `html` with `base` as the base of its relative links. A page's own
    /// `<base href>` stays, resolved against `base` as the page would have
    /// resolved it at its new address; otherwise a `<base>` goes first in
    /// its `<head>`, or before everything when it has none. Only the first
    /// `baseWindow` bytes are looked at, so a page can stream past them.
    public static func withBase(_ html: Data, base: URL) -> Data {
        let html = Data(html)
        // ASCII-only lowering keeps every byte where it was.
        let lower = markup(Data(html.prefix(baseWindow).map { (65...90).contains($0) ? $0 + 32 : $0 }))
        if let own = ownBase(lower) {
            let value = String(decoding: html[own], as: UTF8.self)
            guard let resolved = URL(string: value, relativeTo: base)?.absoluteURL else { return html }
            var out = html
            out.replaceSubrange(own, with: Data(attribute(resolved.absoluteString).utf8))
            return out
        }
        let tag = Data("<base href=\"\(attribute(base.absoluteString))\">".utf8)
        // `<head>` or `<head …>`, never `<header>`.
        let head = [Data("<head>".utf8), Data("<head ".utf8), Data("<head\n".utf8)]
            .compactMap { lower.range(of: $0) }
            .min { $0.lowerBound < $1.lowerBound }
        guard let head, let close = lower[(head.lowerBound + 5)...].firstIndex(of: UInt8(ascii: ">")) else {
            return tag + html
        }
        var out = html
        out.insert(contentsOf: tag, at: close + 1)
        return out
    }

    /// `lower` with comments and the text of scripts and styles blanked,
    /// byte for byte, so only real tags are found in it.
    private static func markup(_ lower: Data) -> Data {
        var out = lower
        let blocks = [("<!--", "-->"), ("<script", "</script"), ("<style", "</style")]
        var at = out.startIndex
        while at < out.endIndex {
            let next = blocks.compactMap { open, close -> (Range<Int>, Data)? in
                out[at...].range(of: Data(open.utf8)).map { ($0, Data(close.utf8)) }
            }.min { $0.0.lowerBound < $1.0.lowerBound }
            guard let (opening, close) = next else { break }
            // A script's or style's own tag stays; its text goes.
            let textStart = close.first == UInt8(ascii: "-")
                ? opening.lowerBound
                : (out[opening.upperBound...].firstIndex(of: UInt8(ascii: ">")).map { $0 + 1 } ?? out.endIndex)
            let end = out[textStart...].range(of: close)
            let textEnd = end.map { close.first == UInt8(ascii: "-") ? $0.upperBound : $0.lowerBound } ?? out.endIndex
            out.replaceSubrange(textStart..<textEnd, with: Data(repeating: UInt8(ascii: " "), count: textEnd - textStart))
            at = max(textEnd, opening.upperBound)
        }
        return out
    }

    /// Where the value of a page's own `<base href="…">` lies, in `lower`.
    private static func ownBase(_ lower: Data) -> Range<Int>? {
        for opening in [Data("<base ".utf8), Data("<base\n".utf8), Data("<base\t".utf8)] {
            guard let tag = lower.range(of: opening),
                  let end = lower[tag.upperBound...].firstIndex(of: UInt8(ascii: ">")),
                  let href = lower[tag.upperBound..<end].range(of: Data("href=".utf8)),
                  href.upperBound < end
            else { continue }
            let quote = lower[href.upperBound]
            guard quote == UInt8(ascii: "\"") || quote == UInt8(ascii: "'") else { continue }
            let valueStart = href.upperBound + 1
            guard let valueEnd = lower[valueStart..<end].firstIndex(of: quote) else { continue }
            return valueStart..<valueEnd
        }
        return nil
    }

    private static func attribute(_ text: String) -> String {
        text.replacingOccurrences(of: "&", with: "&amp;")
            .replacingOccurrences(of: "\"", with: "&quot;")
            .replacingOccurrences(of: "'", with: "&#39;")
            .replacingOccurrences(of: "<", with: "&lt;")
    }

    /// Whether a redirect with `status` repeats the request as it was,
    /// method and body included (307, 308), rather than as a `GET`.
    public static func redirectKeepsMethod(_ status: Int) -> Bool {
        status == 307 || status == 308
    }

    /// The response headers worth handing WebKit: the body arrives decoded
    /// and in full, so its encoding and length go, and cookies stay out of
    /// a page the phone does not keep.
    public static func responseHeaders(_ headers: [String: String]) -> [String: String] {
        let dropped: Set<String> = ["content-encoding", "content-length", "transfer-encoding", "set-cookie", "connection", "location"]
        return headers.filter { !dropped.contains($0.key.lowercased()) }
    }

    /// A page that moves its frame to `target`, which WebKit then asks for
    /// as a navigation: a scheme handler's own redirects do not move the
    /// page, so its relative links would resolve against the old address.
    public static func redirectPage(to target: URL) -> Data {
        let quoted = (try? JSONEncoder().encode(target.absoluteString)).flatMap { String(data: $0, encoding: .utf8) } ?? "\"\""
        let attribute = target.absoluteString
            .replacingOccurrences(of: "&", with: "&amp;")
            .replacingOccurrences(of: "\"", with: "&quot;")
            .replacingOccurrences(of: "<", with: "&lt;")
        // `</` cannot end the script: JSON escapes `/` only optionally.
        let script = quoted.replacingOccurrences(of: "</", with: "<\\/")
        return Data("<!doctype html><meta http-equiv=\"refresh\" content=\"0;url=\(attribute)\"><script>location.replace(\(script))</script>".utf8)
    }
}
