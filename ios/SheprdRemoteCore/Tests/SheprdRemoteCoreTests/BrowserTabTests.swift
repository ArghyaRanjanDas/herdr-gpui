import Foundation
import Testing
@testable import SheprdRemoteCore

struct BrowserTabTests {
    private func workspace(_ extra: String) throws -> Home.Workspace {
        let json = #"{"id":"w1","label":"api","cwd":"/src","chats":[],"terminals":[]"# + extra + "}"
        return try JSONDecoder().decode(Home.Workspace.self, from: Data(json.utf8))
    }

    @Test func anOlderComputerListsNoBrowserTabs() throws {
        let workspace = try workspace("")
        #expect(workspace.browsers == nil)
        #expect(workspace.browserTabs.isEmpty)
    }

    @Test func decodesBrowserTabsInDesktopOrder() throws {
        let workspace = try workspace(#"""
        ,"browsers":[
          {"tab":"7","title":"Settings mockups","kind":"file","start":"/mockups/settings%20v2.html?round=2"},
          {"tab":"8","title":"App","kind":"web","url":"http://localhost:5173/app","start":"/app"},
          {"tab":"9","title":"docs.rs","kind":"web","url":"https://docs.rs/tokio"},
          {"tab":"10","title":"New","kind":"pdf"}
        ]
        """#)
        let tabs = workspace.browserTabs
        #expect(tabs.map(\.tab) == ["7", "8", "9", "10"])
        #expect(tabs[0].kind == .file && tabs[0].served && tabs[0].subtitle == "settings v2.html")
        #expect(tabs[1].served && tabs[1].publicURL == nil && tabs[1].subtitle == "localhost:5173")
        #expect(!tabs[2].served && tabs[2].publicURL == URL(string: "https://docs.rs/tokio") && tabs[2].subtitle == "docs.rs")
        #expect(tabs[3].kind == .other && tabs[3].publicURL == nil)
    }

    @Test func aPublicURLIsOnlyAWebPage() {
        let tab = Home.Browser(tab: "1", title: "x", kind: .web, url: "javascript:alert(1)")
        #expect(tab.publicURL == nil)
    }

    @Test func eachTabIsItsOwnHost() throws {
        #expect(BrowserTabURL.host(of: "7") == "tab-37")
        #expect(BrowserTabURL.tab(ofHost: "TAB-37") == "7")
        #expect(BrowserTabURL.tab(ofHost: BrowserTabURL.host(of: "w1:tab/3")) == "w1:tab/3")
        #expect(BrowserTabURL.tab(ofHost: "tab-3") == nil)
        #expect(BrowserTabURL.tab(ofHost: "example.com") == nil)
    }

    @Test func aPageMapsToTheComputersPath() throws {
        let page = try #require(BrowserTabURL.page(tab: "7", start: "/index.html?x=1"))
        #expect(page.absoluteString == "sheprd-tab://tab-37/index.html?x=1")
        #expect(BrowserTabURL.computerPath(for: page) == "/api/v2/browser/7/page/index.html?x=1")
        let style = try #require(URL(string: "style.css", relativeTo: page)?.absoluteURL)
        #expect(BrowserTabURL.computerPath(for: style) == "/api/v2/browser/7/page/style.css")
        let kit = try #require(URL(string: "/.herdr/kit.css", relativeTo: page)?.absoluteURL)
        #expect(BrowserTabURL.computerPath(for: kit) == "/api/v2/browser/7/page/.herdr/kit.css")
        #expect(BrowserTabURL.computerPath(for: try #require(URL(string: "sheprd-tab://tab-37"))) == "/api/v2/browser/7/page/")
        #expect(BrowserTabURL.computerPath(for: try #require(URL(string: "https://example.com/a"))) == nil)
        #expect(BrowserTabURL.prefix(tab: "a/b c") == "/api/v2/browser/a%2Fb%20c/page")
    }

    @Test func redirectsStayInTheTabOrLeaveForAnotherSite() throws {
        let page = try #require(URL(string: "sheprd-tab://tab-37/app/login"))
        #expect(BrowserTabURL.redirect("/app/home?x=1", from: page)?.absoluteString == "sheprd-tab://tab-37/app/home?x=1")
        #expect(BrowserTabURL.redirect("next", from: page)?.absoluteString == "sheprd-tab://tab-37/app/next")
        #expect(BrowserTabURL.redirect("/api/v2/browser/7/page/done", from: page)?.absoluteString == "sheprd-tab://tab-37/done")
        #expect(BrowserTabURL.redirect("https://github.com/login", from: page)?.absoluteString == "https://github.com/login")
    }

    @Test func onlyContentHeadersReachTheComputer() {
        for header in ["Origin", "Referer", "Cookie", "Authorization", "User-Agent"] {
            #expect(!BrowserTabURL.forwardedHeaders.contains(header.lowercased()), "\(header)")
        }
        for header in ["Accept", "Content-Type", "Range", "If-None-Match"] {
            #expect(BrowserTabURL.forwardedHeaders.contains(header.lowercased()), "\(header)")
        }
    }

    @Test func aDecodedBodyLosesItsEncodingAndCookies() {
        let kept = BrowserTabURL.responseHeaders([
            "Content-Type": "text/html", "Content-Encoding": "gzip", "Content-Length": "12",
            "Set-Cookie": "a=b", "Cache-Control": "no-store", "Location": "/x",
        ])
        #expect(kept == ["Content-Type": "text/html", "Cache-Control": "no-store"])
    }

    @Test func aRedirectPageCannotBreakOutOfItsScript() throws {
        let target = try #require(URL(string: "sheprd-tab://tab-37/a?q=%3C/script%3E&b=\"x\""))
        let html = String(decoding: BrowserTabURL.redirectPage(to: target), as: UTF8.self)
        #expect(html.contains("location.replace("))
        #expect(!html.contains("</script><"))
    }
}

struct ServedNavigationTests {
    private let host = "tab-37"
    private let proxied = URL(string: "http://localhost:5173/app")

    private func decide(_ link: String, mainFrame: Bool = true, newWindow: Bool = false) -> ServedNavigation {
        ServedNavigation.decide(URL(string: link), host: host, proxied: proxied, mainFrame: mainFrame, newWindow: newWindow)
    }

    @Test func theTabsOwnPagesLoadInIt() {
        #expect(decide("sheprd-tab://tab-37/other.html") == .allow)
        #expect(decide("sheprd-tab://tab-37/frame.html", mainFrame: false) == .allow)
        #expect(decide("sheprd-tab://tab-37/popup.html", newWindow: true) == .loadHere(URL(string: "sheprd-tab://tab-37/popup.html")!))
    }

    @Test func anotherTabIsRefused() {
        #expect(decide("sheprd-tab://tab-38/index.html") == .refuse)
    }

    @Test func theDevServersOwnAddressesMapIntoTheTab() {
        #expect(decide("http://localhost:5173/app/settings?x=1#top") == .loadHere(URL(string: "sheprd-tab://tab-37/app/settings?x=1#top")!))
        #expect(decide("http://LOCALHOST:5173/", newWindow: true) == .loadHere(URL(string: "sheprd-tab://tab-37/")!))
        #expect(decide("http://localhost:5174/") == .openOutside(URL(string: "http://localhost:5174/")!))
    }

    @Test func otherSitesOpenOutsideButMayBeEmbedded() {
        #expect(decide("https://docs.rs/tokio") == .openOutside(URL(string: "https://docs.rs/tokio")!))
        #expect(decide("https://docs.rs/tokio", newWindow: true) == .openOutside(URL(string: "https://docs.rs/tokio")!))
        #expect(decide("https://www.youtube.com/embed/x", mainFrame: false) == .allow)
    }

    @Test func framesMayLoadBlankDocumentsButNothingElse() {
        #expect(decide("about:blank", mainFrame: false) == .allow)
        #expect(decide("about:blank") == .refuse)
        for link in ["herdr-remote://pair?x=1", "tel:1", "file:///etc/hosts", "javascript:alert(1)"] {
            #expect(decide(link) == .refuse, "\(link)")
        }
        #expect(ServedNavigation.decide(nil, host: host, proxied: nil, mainFrame: true, newWindow: false) == .refuse)
    }

    @Test func aViewerServesOnlyItsOwnTab() throws {
        let own = try #require(BrowserTabURL.page(tab: "7", start: "/app.js"))
        let other = try #require(BrowserTabURL.page(tab: "8", start: "/secret.js"))
        #expect(BrowserTabURL.computerPath(for: own, in: "7") == "/api/v2/browser/7/page/app.js")
        #expect(BrowserTabURL.computerPath(for: other, in: "7") == nil)
    }

    @Test func thePageOriginGoesUnderItsOwnHeader() {
        let sent = BrowserTabURL.forwarded(["Origin": "sheprd-tab://tab-37", "Accept": "*/*", "Cookie": "a=b"])
        #expect(sent == ["X-Sheprd-Page-Origin": "sheprd-tab://tab-37", "Accept": "*/*"])
    }

    @Test func onlyTemporaryAndPermanentRedirectsRepeatTheRequest() {
        #expect(BrowserTabURL.redirectKeepsMethod(307))
        #expect(BrowserTabURL.redirectKeepsMethod(308))
        for status in [301, 302, 303] { #expect(!BrowserTabURL.redirectKeepsMethod(status)) }
    }

    @Test func fragmentsStayInTheTabAddress() throws {
        let start = try #require(BrowserTabURL.page(tab: "7", start: "/app?x=1#/settings"))
        #expect(start.fragment() == "/settings")
        #expect(BrowserTabURL.computerPath(for: start) == "/api/v2/browser/7/page/app?x=1")
        let asking = try #require(BrowserTabURL.page(tab: "7", start: "/login"))
        let moved = try #require(BrowserTabURL.redirect("/#/settings", from: asking))
        #expect(moved.fragment() == "/settings")
    }

    @Test func aMovedPageResolvesLinksFromItsNewAddress() throws {
        let base = try #require(BrowserTabURL.page(tab: "7", start: "/result/index.html"))
        let page = Data("<!doctype html><html><HEAD lang=en><title>x</title></head></html>".utf8)
        let based = String(decoding: BrowserTabURL.withBase(page, base: base), as: UTF8.self)
        #expect(based == "<!doctype html><html><HEAD lang=en><base href=\"sheprd-tab://tab-37/result/index.html\"><title>x</title></head></html>")
        let bare = String(decoding: BrowserTabURL.withBase(Data("<p>hi</p>".utf8), base: base), as: UTF8.self)
        #expect(bare.hasPrefix("<base href=") && bare.hasSuffix("<p>hi</p>"))
        let header = String(decoding: BrowserTabURL.withBase(Data("<header>x</header>".utf8), base: base), as: UTF8.self)
        #expect(header.hasPrefix("<base href=") && header.hasSuffix("<header>x</header>"))
    }

    @Test func aMovedPageKeepsItsOwnBase() throws {
        let base = try #require(BrowserTabURL.page(tab: "7", start: "/result/index.html"))
        let page = Data("<html><head><BASE href='assets/'><link href=style.css></head></html>".utf8)
        let based = String(decoding: BrowserTabURL.withBase(page, base: base), as: UTF8.self)
        #expect(based == "<html><head><BASE href='sheprd-tab://tab-37/result/assets/'><link href=style.css></head></html>")
        let rooted = Data("<head><base href=\"/assets/\"></head>".utf8)
        let kept = String(decoding: BrowserTabURL.withBase(rooted, base: base), as: UTF8.self)
        #expect(kept == "<head><base href=\"sheprd-tab://tab-37/assets/\"></head>")
    }

    @Test func aBaseInACommentOrScriptIsNotThePages() throws {
        let base = try #require(BrowserTabURL.page(tab: "7", start: "/result/index.html"))
        let page = Data("<html><head><!-- <base href=\"/assets/\"> --><script>let t = '<base href=\"/x/\">'</script></head></html>".utf8)
        let based = String(decoding: BrowserTabURL.withBase(page, base: base), as: UTF8.self)
        #expect(based.hasPrefix("<html><head><base href=\"sheprd-tab://tab-37/result/index.html\"><!-- <base href=\"/assets/\">"))
        #expect(based.contains("'<base href=\"/x/\">'"))
    }

    @Test func quotedTagsDoNotHideThePagesBase() throws {
        let base = try #require(BrowserTabURL.page(tab: "7", start: "/result/index.html"))
        let page = Data("<head><meta content=\"Use <script> tags\"><base href=\"/assets/\"></head>".utf8)
        let based = String(decoding: BrowserTabURL.withBase(page, base: base), as: UTF8.self)
        #expect(based == "<head><meta content=\"Use <script> tags\"><base href=\"sheprd-tab://tab-37/assets/\"></head>")
        let unquoted = Data("<head><base href=/assets/ target=_self></head>".utf8)
        #expect(String(decoding: BrowserTabURL.withBase(unquoted, base: base), as: UTF8.self)
            == "<head><base href=sheprd-tab://tab-37/assets/ target=_self></head>")
    }
}
