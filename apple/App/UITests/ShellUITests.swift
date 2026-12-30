import XCTest

@MainActor
class GrytUITestCase: XCTestCase {
    let env = ProcessInfo.processInfo.environment
    var app: XCUIApplication!
    var wide: Bool { app.windows.firstMatch.frame.width >= 640 }

    override func setUp() async throws {
        continueAfterFailure = false
        guard let host = env["GRYT_TEST_HOST"] else { throw XCTSkip("GRYT_TEST_HOST isn't set") }
        app = XCUIApplication()
        app.launchEnvironment["GRYT_DEV_NICKNAME"] = env["GRYT_TEST_NICKNAME"] ?? "Juno"
        app.launchEnvironment["GRYT_DEV_MIC"] = env["GRYT_TEST_MIC"]
        app.launchEnvironment["GRYT_DEV_SILENT"] = "1"
        app.launchEnvironment["GRYT_DEV_RELAY"] = env["GRYT_TEST_RELAY"]
        app.launchArguments = ["-gryt.terms", #"{version="2026-09-03";}"#]
        app.launch()
        if app.buttons["Get started"].waitForExistence(timeout: 3) { app.buttons["Get started"].tap() }
        if app.buttons["Add a server"].waitForExistence(timeout: 3), !app.buttons["general"].exists {
            app.buttons["Add a server"].firstMatch.tap()
            let field = app.textFields["Invite link or server address"]
            XCTAssert(field.waitForExistence(timeout: 3))
            field.typeText(host)
            app.buttons["Add this server"].tap()
        }
        XCTAssert(app.buttons["general"].waitForExistence(timeout: 20), "the channel list never arrived")
    }

    func shot(_ name: String) {
        guard let dir = env["GRYT_SHOT_DIR"] else { return }
        let url = URL(fileURLWithPath: dir).appendingPathComponent("\(name)-\(wide ? "ipad" : "phone").png")
        try? XCUIScreen.main.screenshot().pngRepresentation.write(to: url)
    }
}

final class ShellUITests: GrytUITestCase {
    func testMembers() {
        let me = app.launchEnvironment["GRYT_DEV_NICKNAME"]!
        shot("server")
        app.buttons["Who's about"].tap()
        XCTAssert(app.staticTexts["Members"].waitForExistence(timeout: 3))
        XCTAssert(app.staticTexts[me].waitForExistence(timeout: 5), "you aren't in the member list")
        shot("members")
        app.buttons["Close"].firstMatch.tap()
        XCTAssert(app.staticTexts["Members"].waitForNonExistence(timeout: 3))
    }

    func testRail() throws {
        guard wide else { throw XCTSkip("the rail is a wide-screen column") }
        XCTAssert(app.buttons["Harbour"].exists || app.buttons["Harbour. Server menu"].exists)
        XCUIDevice.shared.orientation = .landscapeLeft
        defer { XCUIDevice.shared.orientation = .portrait }
        XCTAssert(app.staticTexts["Members"].waitForExistence(timeout: 3), "the members column is missing")
        XCTAssertFalse(app.buttons["Who's about"].exists)
        shot("sideways")
        app.buttons["Add a server"].firstMatch.tap()
        XCTAssert(app.textFields["Invite link or server address"].waitForExistence(timeout: 3))
        shot("rail-add")
    }
}

final class ServerHeaderUITests: GrytUITestCase {
    func testBannerAndMenu() throws {
        guard let server = env["GRYT_TEST_BANNER"] else { throw XCTSkip("GRYT_TEST_BANNER names a server with a banner") }
        for _ in 1...2 where app.buttons["Not now"].waitForExistence(timeout: 5) { app.buttons["Not now"].tap() }
        let name = app.buttons["\(server). Server menu"]
        XCTAssert(name.waitForExistence(timeout: 5))
        Thread.sleep(forTimeInterval: 3)
        shot("server-banner")
        name.tap()
        XCTAssert(app.buttons["Copy address"].waitForExistence(timeout: 3), "the name doesn't open the menu")
        shot("server-menu")
        app.buttons["Notifications"].firstMatch.tap()
        app.buttons["Only mentions"].tap()
        name.tap()
        app.buttons["Notifications"].firstMatch.tap()
        XCTAssert(app.buttons["Only mentions"].isSelected, "the level wasn't kept")
        app.buttons["Default"].tap()
        app.buttons["Switch server"].tap()
        let row = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "\(server), ")).firstMatch
        XCTAssert(row.waitForExistence(timeout: 3), "the icon doesn't open the server list")
        row.press(forDuration: 1)
        XCTAssert(app.buttons["Copy address"].waitForExistence(timeout: 3), "holding a server shows no menu")
        shot("server-held")
    }
}
