import XCTest

// Two guests of one server on one phone, so anything held over from one shows up in the other.
final class AccountsUITests: GrytUITestCase {
    override func setUp() async throws {
        continueAfterFailure = false
        guard env["GRYT_TEST_ACCOUNTS"] != nil else { throw XCTSkip("GRYT_TEST_ACCOUNTS wants a fresh install and GRYT_TEST_HOST") }
        app = XCUIApplication()
        app.launchEnvironment["GRYT_DEV_SILENT"] = "1"
        app.launchArguments = ["-gryt.terms", #"{version="2026-09-03";}"#, "-gryt.onboardingTour", "YES"]
        app.launch()
        if app.buttons["Get started"].waitForExistence(timeout: 5) { app.buttons["Get started"].tap() }
        join()
    }

    private func join() {
        XCTAssert(app.buttons["Add a server"].firstMatch.waitForExistence(timeout: 15), "there's a server already")
        app.buttons["Add a server"].firstMatch.tap()
        let field = app.textFields["Invite link or server address"]
        XCTAssert(field.waitForExistence(timeout: 3))
        field.typeText(env["GRYT_TEST_HOST"]!)
        app.buttons["Add this server"].tap()
        connected()
    }

    private func connected() {
        XCTAssert(app.buttons["general"].waitForExistence(timeout: 25), "the channel list never arrived")
        if app.buttons["Not now"].waitForExistence(timeout: 2) { app.buttons["Not now"].tap() }
    }

    private func name() -> String {
        app.buttons["You"].tap()
        let field = app.textFields["Nickname"]
        XCTAssert(field.waitForExistence(timeout: 5))
        return field.value as? String ?? ""
    }

    private func shown(_ text: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@ OR value CONTAINS %@", text, text)).firstMatch
    }

    private func write(_ text: String) {
        app.buttons["general"].tap()
        let field = app.textViews["Message #general"]
        XCTAssert(field.waitForExistence(timeout: 10))
        sleep(1)
        field.tap()
        field.typeText(text)
        app.buttons["Send"].tap()
        XCTAssert(shown(text).waitForExistence(timeout: 10))
        app.buttons["Back"].tap()
    }

    private func tab(_ name: String) { app.buttons.matching(NSPredicate(format: "label == %@ OR label BEGINSWITH %@", name, "\(name), ")).firstMatch.tap() }

    private func openList() {
        app.buttons["You"].tap()
        app.buttons["Switch account"].tap()
        XCTAssert(app.buttons["Add account"].waitForExistence(timeout: 5))
    }

    private func pick(_ name: String) {
        openList()
        app.buttons[name].firstMatch.tap()
        connected()
        XCTAssertEqual(self.name(), name)
    }

    func testTwoAccountsOnOneServerStayApart() {
        write("From the first")
        let first = name()
        openList()
        shot("one")
        app.buttons["Add account"].tap()
        shot("add")
        app.buttons["Use without an account"].tap()
        join()
        write("From the second")
        let second = name()
        XCTAssertNotEqual(first, second)

        app.buttons["Messages"].tap()
        app.buttons["New message"].tap()
        let person = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "\(first) on ")).firstMatch
        XCTAssert(person.waitForExistence(timeout: 10), "\(first) isn't on the server")
        person.tap()
        let field = app.textViews["Message \(first)"]
        XCTAssert(field.waitForExistence(timeout: 10))
        sleep(1)
        for _ in 0 ..< 3 where !app.keyboards.firstMatch.waitForExistence(timeout: 2) { field.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.5)).tap() }
        field.typeText("Hello from the second")
        app.buttons["Send"].tap()
        XCTAssert(shown("Hello from the second").waitForExistence(timeout: 10))
        app.buttons["Back"].tap()
        app.buttons["Server"].tap()
        app.buttons["Who's about"].tap()
        let row = app.descendants(matching: .any)[first].firstMatch
        XCTAssert(row.waitForExistence(timeout: 5))
        row.press(forDuration: 1)
        app.buttons["Add friend"].tap()
        app.buttons["Close"].firstMatch.tap()
        XCTAssert(app.staticTexts["Members"].waitForNonExistence(timeout: 3))

        openList()
        XCTAssert(app.buttons["\(second), in use"].exists)
        shot("two")
        app.buttons["Back"].tap()
        pick(first)
        let chat = { (name: String) in self.app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", name)).firstMatch }
        tab("Notifications")
        XCTAssert(shown("Friend request").waitForExistence(timeout: 10), "the first account never heard from the second")
        shot("first-notifications")
        tab("Messages")
        sleep(2)
        shot("first-messages")
        XCTAssertFalse(chat(first).exists, "the second account's chat is in the first one's list")

        app.terminate()
        app.launch()
        connected()
        XCTAssertEqual(name(), first)
        pick(second)
        tab("Messages")
        XCTAssert(chat(first).waitForExistence(timeout: 10), "the second account lost its chat")
        shot("second-messages")
        tab("Notifications")
        sleep(2)
        shot("second-notifications")
        XCTAssertFalse(shown("Friend request").exists, "the first account's request is in the second one's list")

        openList()
        app.buttons["More for \(second)"].tap()
        app.buttons["Remove from this phone"].tap()
        XCTAssert(app.staticTexts["\(second) is only on this phone. Without its 24 words, nobody can get it back."].waitForExistence(timeout: 3))
        shot("remove")
        app.buttons["Remove"].tap()
        connected()
        XCTAssertEqual(name(), first)
        openList()
        XCTAssertFalse(app.buttons[second].exists)
    }
}
