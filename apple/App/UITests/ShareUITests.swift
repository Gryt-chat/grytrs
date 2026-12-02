import XCTest

final class ShareUITests: XCTestCase {
    func testPhotoFromPhotos() {
        continueAfterFailure = false
        let photos = XCUIApplication(bundleIdentifier: "com.apple.mobileslideshow")
        photos.launchArguments = ["-AppleLanguages", "(en)"]
        photos.launch()
        let grid = photos.images.matching(identifier: "PXGGridLayout-Info")
        XCTAssert(grid.firstMatch.waitForExistence(timeout: 10), "Photos has nothing to share; add one with simctl addmedia")
        grid.element(boundBy: grid.count - 1).tap()
        let share = photos.buttons["Share"].firstMatch
        XCTAssert(share.waitForExistence(timeout: 5))
        share.tap()
        let gryt = photos.descendants(matching: .any).matching(identifier: "Gryt").firstMatch
        XCTAssert(gryt.waitForExistence(timeout: 10), "Gryt isn't in the share sheet")
        gryt.tap()
        let app = XCUIApplication()
        XCTAssert(app.staticTexts["Share to"].waitForExistence(timeout: 15), "the share never reached the app")
        XCTAssert(app.images.firstMatch.exists, "the shared photo isn't in the sheet")
        if let dir = ProcessInfo.processInfo.environment["GRYT_SHOT_DIR"] {
            try? XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(fileURLWithPath: dir).appending(path: "share.png"))
        }
    }
}
