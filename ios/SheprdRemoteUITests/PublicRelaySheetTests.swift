import XCTest

final class PublicRelaySheetTests: XCTestCase {
    @MainActor
    func testBrowseAndDismissKeepsManualEntryAvailable() {
        let app = XCUIApplication()
        app.launchArguments = ["-demo", "YES", "-tab", "settings", "-openRelays", "YES", "-provisionalAlerts", "YES"]
        app.launch()
        let browse = app.buttons["Browse public relays"]
        XCTAssertTrue(browse.waitForExistence(timeout: 10))
        browse.tap()
        XCTAssertTrue(app.navigationBars["Public relays"].waitForExistence(timeout: 5))
        app.buttons["Done"].tap()
        XCTAssertTrue(browse.waitForExistence(timeout: 5))
        let address = app.textFields.firstMatch
        if !address.isHittable { app.swipeUp() }
        XCTAssertTrue(address.isHittable)
        address.tap()
        address.typeText("relay.example.org")
        XCTAssertTrue(app.buttons["Add Relay"].isEnabled)
    }
}
