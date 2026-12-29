import XCTest

final class VoiceUITests: GrytUITestCase {
    func testJoinMuteShrinkAndLeave() throws {
        guard let peer = env["GRYT_TEST_VOICE_PEER"] else { throw XCTSkip("GRYT_TEST_VOICE_PEER names a member talking in the voice channel") }
        let me = app.launchEnvironment["GRYT_DEV_NICKNAME"]!
        let channel = env["GRYT_TEST_VOICE_CHANNEL"] ?? "Lounge"
        app.buttons[channel].tap()
        XCTAssert(app.buttons["Leave"].waitForExistence(timeout: 10), "the call never opened")
        XCTAssert(app.descendants(matching: .any)["\(peer), speaking"].waitForExistence(timeout: 20), "\(peer) is never heard")
        if env["GRYT_TEST_MIC"] != nil {
            XCTAssert(app.descendants(matching: .any)["\(me), speaking"].waitForExistence(timeout: 10), "your own mic is never heard")
        }
        shot("call")
        app.buttons["Mute"].tap()
        XCTAssert(app.buttons["Unmute"].waitForExistence(timeout: 3))
        XCTAssert(app.descendants(matching: .any)["\(me), muted"].waitForExistence(timeout: 5), "your tile doesn't say muted")
        app.buttons["Shrink the call"].tap()
        let back = app.buttons["Show the call, \(channel)"]
        XCTAssert(back.waitForExistence(timeout: 3), "no way back into the call")
        XCTAssert(app.staticTexts[me].waitForExistence(timeout: 5), "you aren't listed under the channel")
        shot("call-shrunk")
        back.tap()
        app.buttons["Leave"].tap()
        XCTAssert(back.waitForNonExistence(timeout: 3))
        XCTAssert(app.staticTexts[me].waitForNonExistence(timeout: 10), "you're still listed under the channel")
    }
}

final class VolumeUITests: GrytUITestCase {
    func testHoldingSomebodySetsHowLoudTheyAre() throws {
        guard let peer = env["GRYT_TEST_VOLUME_PEER"] else { throw XCTSkip("GRYT_TEST_VOLUME_PEER names a member in the voice channel") }
        if app.buttons["Not now"].waitForExistence(timeout: 5) { app.buttons["Not now"].tap() }
        app.buttons[env["GRYT_TEST_VOICE_CHANNEL"] ?? "Lounge"].tap()
        XCTAssert(app.buttons["Leave"].waitForExistence(timeout: 10), "the call never opened")
        let tile = app.descendants(matching: .any).matching(NSPredicate(format: "label BEGINSWITH %@", peer)).firstMatch
        XCTAssert(tile.waitForExistence(timeout: 10))
        sleep(2)
        tile.press(forDuration: 0.8)
        let slider = app.sliders["Volume"]
        XCTAssert(slider.waitForExistence(timeout: 5), "holding their tile opened nothing")
        XCTAssertEqual(slider.value as? String, "100%")
        slider.adjust(toNormalizedSliderPosition: 0.9)
        let louder = NSPredicate(format: "value != '100%'")
        XCTAssertEqual(XCTWaiter().wait(for: [expectation(for: louder, evaluatedWith: slider)], timeout: 5), .completed)
        shot("volume")
        app.buttons["Reset volume"].tap()
        XCTAssertEqual(XCTWaiter().wait(for: [expectation(for: NSPredicate(format: "value == '100%'"), evaluatedWith: slider)], timeout: 5), .completed)
    }
}

// The simulator sends a drawn picture: only a phone can broadcast its screen.
final class ScreenUITests: GrytUITestCase {
    func testSharingTheScreenAndStopping() throws {
        guard env["GRYT_TEST_SCREEN"] != nil else { throw XCTSkip("set GRYT_TEST_SCREEN with an SFU that carries video") }
        if app.buttons["Not now"].waitForExistence(timeout: 5) { app.buttons["Not now"].tap() }
        app.buttons[env["GRYT_TEST_VOICE_CHANNEL"] ?? "Lounge"].tap()
        let share = app.buttons["Share your screen"]
        XCTAssert(share.waitForExistence(timeout: 15))
        share.tap()
        let stop = app.buttons["Stop sharing your screen"]
        XCTAssert(stop.waitForExistence(timeout: 5))
        sleep(UInt32(env["GRYT_TEST_SCREEN"]!) ?? 3)
        shot("screen-share")
        stop.tap()
        XCTAssert(share.waitForExistence(timeout: 5))
        app.buttons["Leave"].tap()
    }
}

final class VoiceSwitchUITests: GrytUITestCase {
    func testMovingToAnotherChannelKeepsTheCallAndTheMute() throws {
        guard let other = env["GRYT_TEST_OTHER_VOICE_CHANNEL"] else { throw XCTSkip("GRYT_TEST_OTHER_VOICE_CHANNEL names a second voice channel") }
        let channel = env["GRYT_TEST_VOICE_CHANNEL"] ?? "Lounge"
        app.buttons[channel].tap()
        XCTAssert(app.buttons["Mute"].waitForExistence(timeout: 10))
        app.buttons["Mute"].tap()
        app.buttons["Shrink the call"].tap()
        app.buttons[other].tap()
        XCTAssert(app.staticTexts[other].waitForExistence(timeout: 5), "the call isn't showing the new channel")
        XCTAssert(app.buttons["Unmute"].waitForExistence(timeout: 3), "moving unmuted the mic")
        sleep(3)
        XCTAssert(app.buttons["Leave"].exists, "the call disappeared after moving")
        app.buttons["Leave"].tap()
        XCTAssert(app.buttons["Show the call, \(other)"].waitForNonExistence(timeout: 3))
    }

    func testARefusedMicrophoneSaysSo() throws {
        guard env["GRYT_TEST_MIC_REFUSED"] != nil else { throw XCTSkip("set GRYT_TEST_MIC_REFUSED after revoking the microphone for the app") }
        app.buttons[env["GRYT_TEST_VOICE_CHANNEL"] ?? "Lounge"].tap()
        XCTAssert(app.staticTexts["Gryt needs the microphone for voice."].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Leave"].exists)
    }
}
