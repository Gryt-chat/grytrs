import XCTest

@MainActor
final class ScanUITests: XCTestCase {
    var app: XCUIApplication!
    let fixtureWords = "wonder clump symptom shift identify bottom tumble question will cross actor crystal lunch fish spin entire squirrel magic frost casual elegant remove goose staff"

    func launch(scan: String? = nil, camera reset: Bool = false) {
        continueAfterFailure = false
        app = XCUIApplication()
        app.launchEnvironment["GRYT_DEV_NICKNAME"] = "Juno"
        app.launchEnvironment["GRYT_DEV_SILENT"] = "1"
        app.launchEnvironment["GRYT_TEST_SCAN"] = scan
        if reset { app.resetAuthorizationStatus(for: .camera) }
        app.launch()
        if app.buttons["Get started"].waitForExistence(timeout: 3) { app.buttons["Get started"].tap() }
        app.buttons["You"].tap()
    }

    func testARefusedCameraPointsToSettingsAndKeepsTyping() {
        launch(camera: true)
        app.buttons["Link a device"].tap()
        app.buttons["Scan the code"].tap()
        let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        let prompt = springboard.alerts.firstMatch
        XCTAssert(prompt.waitForExistence(timeout: 5), "no camera prompt")
        let refuse = prompt.buttons.element(boundBy: 0)
        refuse.tap()
        XCTAssert(app.staticTexts["Gryt can’t use the camera"].waitForExistence(timeout: 5))
        XCTAssert(app.buttons["Open Settings"].exists)
        XCTAssert(app.textFields["Code"].isHittable)
        app.buttons["Stop scanning"].tap()
        app.buttons["Scan the code"].tap()
        XCTAssert(app.buttons["Open Settings"].waitForExistence(timeout: 3), "a second ask should go straight to Settings")
    }

    func testACodeThatIsNotGrytStartsNothing() {
        launch(scan: "https://example.com/menu")
        app.buttons["Link a device"].tap()
        app.buttons["Scan the code"].tap()
        XCTAssert(app.staticTexts["That isn't a Gryt link code."].waitForExistence(timeout: 5))
        XCTAssertFalse(app.staticTexts["Waiting for the new device…"].exists)
        XCTAssert(app.textFields["Code"].exists)
    }

    func testScannedWordsOnlyFillTheField() {
        launch(scan: fixtureWords)
        app.buttons["Your identity"].tap()
        app.buttons["Scan a code instead"].tap()
        let field = app.textViews["Your twenty-four words"].exists ? app.textViews["Your twenty-four words"] : app.textFields["Your twenty-four words"]
        let filled = NSPredicate { field, _ in ((field as? XCUIElement)?.value as? String)?.split(separator: " ").count == 24 }
        XCTAssertEqual(XCTWaiter().wait(for: [XCTNSPredicateExpectation(predicate: filled, object: field)], timeout: 5), .completed, "the scan didn't fill the field")
        XCTAssert(app.descendants(matching: .any)["Hidden word 1"].exists)
        XCTAssertFalse(app.staticTexts["Restored"].exists)
        XCTAssert(app.buttons["Scan a code instead"].exists, "the camera should stop after one code")
    }
}
