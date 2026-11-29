import XCTest

final class ChatTitleRibbonTests: XCTestCase {
    @MainActor
    func testTitleOpensSessionSettings() {
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-demoChat", "c1", "-hideDemoBar", "YES", "-provisionalAlerts", "YES"]
        app.launch()
        let title = app.buttons["chat-session-title"]
        XCTAssertTrue(title.waitForExistence(timeout: 10))
        title.tap()
        XCTAssertTrue(app.navigationBars["Session"].waitForExistence(timeout: 5))
    }
}
