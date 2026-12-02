import XCTest

final class IdentityUITests: GrytUITestCase {
    func testWordsStayHiddenUntilShownAndRestoreTakesThemBack() {
        app.buttons["You"].tap()
        app.buttons["Your identity"].tap()
        XCTAssert(app.descendants(matching: .any)["Hidden word 1"].waitForExistence(timeout: 3))
        XCTAssertEqual(app.descendants(matching: .any).matching(identifier: "recovery-word").count, 24)
        shot("identity-hidden")
        app.buttons["Show my words"].tap()
        XCTAssert(app.descendants(matching: .any)["Hidden word 1"].waitForNonExistence(timeout: 5))
        app.buttons["Copy to clipboard"].tap()
        app.buttons["Hide my words"].tap()
        XCTAssert(app.descendants(matching: .any)["Hidden word 24"].waitForExistence(timeout: 3))

        let field = app.textViews["Your twenty-four words"].exists ? app.textViews["Your twenty-four words"] : app.textFields["Your twenty-four words"]
        field.tap()
        field.typeText("owl owl owl")
        app.buttons["Restore"].tap()
        XCTAssert(app.staticTexts["That is 3 words — an identity backup is 24."].waitForExistence(timeout: 5))
        XCTAssertEqual(field.value as? String, "owl owl owl", "wrong words shouldn't clear the field")

        field.tap()
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 11))
        field.press(forDuration: 1.2)
        let paste = app.menuItems["Paste"].exists ? app.menuItems["Paste"] : app.buttons["Paste"]
        XCTAssert(paste.waitForExistence(timeout: 3))
        paste.tap()
        app.buttons["Restore"].tap()
        XCTAssert(app.staticTexts["Restored"].waitForExistence(timeout: 5))
        app.buttons["Back"].tap()
        app.buttons["Server"].tap()
        XCTAssert(app.buttons["general"].waitForExistence(timeout: 20), "the server didn't take the restored identity")
    }

    func testDevicesListThisOne() {
        app.buttons["You"].tap()
        app.buttons["Your devices"].tap()
        XCTAssert(app.staticTexts["This device"].waitForExistence(timeout: 15))
        shot("devices")
    }
}

@MainActor
final class LinkUITests: XCTestCase {
    let env = ProcessInfo.processInfo.environment
    var app: XCUIApplication!

    override func setUp() async throws {
        continueAfterFailure = false
        guard let relay = env["GRYT_TEST_RELAY"] else { throw XCTSkip("needs GRYT_TEST_RELAY") }
        app = XCUIApplication()
        app.launchEnvironment["GRYT_DEV_NICKNAME"] = "Juno"
        app.launchEnvironment["GRYT_DEV_SILENT"] = "1"
        app.launchEnvironment["GRYT_DEV_RELAY"] = relay
        app.launch()
        if app.buttons["Get started"].waitForExistence(timeout: 3) { app.buttons["Get started"].tap() }
    }

    func shot(_ name: String) {
        guard let dir = env["GRYT_SHOT_DIR"] else { return }
        try? XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(fileURLWithPath: dir).appendingPathComponent("\(name).png"))
    }

    func testANewPhoneLinksFromAnotherDevice() throws {
        guard let file = env["GRYT_TEST_LINK_CODE_FILE"] else { throw XCTSkip("needs a test approver") }
        guard app.staticTexts["No servers yet"].waitForExistence(timeout: 5) else { throw XCTSkip("needs a fresh install with no servers") }
        app.buttons["Link this device"].tap()
        let code = app.descendants(matching: .any)["link-code"]
        XCTAssert(code.waitForExistence(timeout: 10))
        XCTAssert(app.images["Linking code as a QR code"].waitForExistence(timeout: 5))
        shot("link-this")
        try code.label.replacingOccurrences(of: "Linking code ", with: "").write(toFile: file, atomically: true, encoding: .utf8)
        let linked = app.staticTexts["This phone is linked to Test laptop."].waitForExistence(timeout: 60)
        if !linked { shot("link-this-failed") }
        XCTAssert(linked)
        app.buttons["Done"].tap()
        app.buttons["Server"].tap()
        XCTAssert(app.buttons["general"].waitForExistence(timeout: 20), "the linked server didn't open")
    }

    func testAPhoneWithASeedIsWarnedBeforeItLinks() {
        app.buttons["You"].tap()
        app.buttons["Your identity"].tap()
        app.buttons["Show my words"].tap()
        app.buttons["Hide my words"].tap()
        app.buttons["Back"].tap()
        app.buttons["Link this device"].tap()
        XCTAssert(app.buttons["Link anyway"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.descendants(matching: .any)["link-code"].exists)
        shot("link-warn")
        app.buttons["Link anyway"].tap()
        XCTAssert(app.descendants(matching: .any)["link-code"].waitForExistence(timeout: 10))
    }

    func shown() throws -> [String] {
        guard let file = env["GRYT_TEST_APPROVE_CODE_FILE"] else { throw XCTSkip("needs a test device to approve") }
        var lines: [String]?
        for _ in 0..<50 where lines == nil {
            lines = try? String(contentsOfFile: file, encoding: .utf8).split(separator: "\n").map(String.init)
            if lines == nil { Thread.sleep(forTimeInterval: 0.2) }
        }
        return try XCTUnwrap(lines)
    }

    func testApprovingAnotherDevice() throws {
        let code = try shown()[0]
        app.buttons["You"].tap()
        app.buttons["Link a device"].tap()
        let field = app.textFields["Code"]
        XCTAssert(field.waitForExistence(timeout: 3))
        field.tap()
        field.typeText(code)
        app.buttons["Link"].tap()
        approve()
    }

    func testApprovingByScanningTheCode() throws {
        let qr = try XCTUnwrap(shown()[safe: 1])
        app.terminate()
        app.launchEnvironment["GRYT_TEST_SCAN"] = qr
        app.launch()
        app.buttons["You"].tap()
        app.buttons["Link a device"].tap()
        app.buttons["Scan the code"].tap()
        approve()
    }

    func testRefusingTheScreenLockKeepsTheMatchStep() throws {
        guard env["GRYT_TEST_OWNER_REFUSE"] != nil else { throw XCTSkip("needs a passcode prompt and no Face ID") }
        let code = try shown()[0]
        app.buttons["You"].tap()
        app.buttons["Link a device"].tap()
        app.textFields["Code"].tap()
        app.textFields["Code"].typeText(code)
        app.buttons["Link"].tap()
        XCTAssert(app.buttons["They match"].waitForExistence(timeout: 15))
        app.buttons["They match"].tap()
        let cancel = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons.matching(NSPredicate(format: "label IN {'Cancel', 'Avbryt'}")).firstMatch
        XCTAssert(cancel.waitForExistence(timeout: 5), "no screen lock prompt")
        cancel.tap()
        XCTAssert(app.staticTexts["Not linked yet"].waitForExistence(timeout: 5))
        XCTAssert(app.buttons["They match"].exists)
    }

    func approve() {
        XCTAssert(app.buttons["They match"].waitForExistence(timeout: 15))
        XCTAssert(app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Near ' OR label BEGINSWITH 'Its location'")).count == 1, "no line about where the device is")
        XCTAssert(app.descendants(matching: .any)["link-emoji"].exists)
        shot("link-confirm")
        app.buttons["They match"].tap()
        let lock = XCUIApplication(bundleIdentifier: "com.apple.springboard").secureTextFields.firstMatch
        if lock.waitForExistence(timeout: 5) { lock.typeText("1234\n") }
        let linked = app.staticTexts["Test tablet is linked."].waitForExistence(timeout: 60)
        if !linked { shot("approve-failed") }
        XCTAssert(linked)
    }
}

extension Array {
    subscript(safe i: Int) -> Element? { indices.contains(i) ? self[i] : nil }
}
