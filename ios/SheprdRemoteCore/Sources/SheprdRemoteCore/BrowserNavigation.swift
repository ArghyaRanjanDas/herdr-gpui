import Foundation

/// What the in-app browser does with a navigation. Links come from
/// untrusted text (agents' answers, GitHub comments), so the browser only
/// shows web pages: anything else, such as another app's URL scheme, is
/// refused rather than handed to the system.
public enum BrowserNavigation: Equatable, Sendable {
    /// Load it where it was headed.
    case allow
    /// A link meant for a new window: the browser has one page, which
    /// loads it instead, so its history stacks up behind the back button.
    case loadHere
    /// Not a web page.
    case refuse

    /// The schemes a page may show at the top level.
    public static let webSchemes: Set<String> = ["http", "https"]
    /// What a page's own frames load beside the web: blank and generated
    /// documents.
    static let frameSchemes: Set<String> = ["about", "blob", "data"]

    /// How to treat `url`: headed for the main frame or one of its frames,
    /// or for a new window (no target frame).
    public static func decide(_ url: URL?, mainFrame: Bool, newWindow: Bool) -> Self {
        let scheme = url?.scheme?.lowercased() ?? ""
        if webSchemes.contains(scheme) { return newWindow ? .loadHere : .allow }
        if !mainFrame, !newWindow, frameSchemes.contains(scheme) { return .allow }
        return .refuse
    }
}

/// What the viewer of a tab the computer serves (`BrowserTabURL`) does with
/// a navigation: its own tab's pages load in it, a page of the desktop's
/// dev server maps into the tab, and other sites open where the link
/// opening setting says, never in the tab.
public enum ServedNavigation: Equatable, Sendable {
    case allow
    /// Load this in the viewer's one page instead.
    case loadHere(URL)
    /// Open this outside the viewer: the in-app browser or Safari.
    case openOutside(URL)
    case refuse

    /// How to treat `url` in the viewer of the tab at `host`, whose desktop
    /// page is on `proxied` (a localhost dev server's address), if any.
    public static func decide(_ url: URL?, host: String, proxied: URL?, mainFrame: Bool, newWindow: Bool) -> Self {
        guard let url else { return .refuse }
        let scheme = url.scheme?.lowercased() ?? ""
        if scheme == BrowserTabURL.scheme {
            guard url.host()?.lowercased() == host.lowercased() else { return .refuse }
            return newWindow ? .loadHere(url) : .allow
        }
        if BrowserNavigation.webSchemes.contains(scheme) {
            if let proxied, let mapped = mapped(url, from: proxied, host: host) {
                // A frame of it cannot be moved into the tab from here.
                return mainFrame || newWindow ? .loadHere(mapped) : .refuse
            }
            // A page's own frames may embed other sites, as on the desktop.
            if !mainFrame, !newWindow { return .allow }
            return .openOutside(url)
        }
        if !mainFrame, !newWindow, BrowserNavigation.frameSchemes.contains(scheme) { return .allow }
        return .refuse
    }

    /// `url` in the tab, when it is on the same origin as the desktop's page.
    private static func mapped(_ url: URL, from proxied: URL, host: String) -> URL? {
        guard url.scheme?.lowercased() == proxied.scheme?.lowercased(),
              url.host()?.lowercased() == proxied.host()?.lowercased(),
              (url.port ?? defaultPort(url)) == (proxied.port ?? defaultPort(proxied)) else { return nil }
        var path = url.path(percentEncoded: true)
        if path.isEmpty { path = "/" }
        if let query = url.query(percentEncoded: true) { path += "?" + query }
        if let fragment = url.fragment(percentEncoded: true) { path += "#" + fragment }
        return URL(string: "\(BrowserTabURL.scheme)://\(host)\(path)")
    }

    private static func defaultPort(_ url: URL) -> Int {
        url.scheme?.lowercased() == "https" ? 443 : 80
    }
}

extension BrowserNavigation {
    /// Whether a load's failure is worth telling the reader. A load cut
    /// short on purpose is not: another one replaced it (a tapped link, a
    /// new window loaded here) or the decider refused it.
    public static func reports(_ error: NSError) -> Bool {
        let cancelled = error.domain == NSURLErrorDomain && error.code == NSURLErrorCancelled
        // WebKitErrorFrameLoadInterruptedByPolicyChange, which WebKit's
        // headers declare but Foundation does not.
        let interrupted = error.domain == "WebKitErrorDomain" && error.code == 102
        return !cancelled && !interrupted
    }
}
