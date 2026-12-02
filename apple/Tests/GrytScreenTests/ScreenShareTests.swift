import CoreMedia
import CoreVideo
@testable import GrytScreen
import XCTest

final class ScreenShareTests: XCTestCase {
    func testAFrameFromTheUploaderArrivesAtTheInbox() throws {
        let path = "/tmp/gryt-screen-\(getpid())"
        let got = expectation(description: "frame")
        nonisolated(unsafe) var frames: [ScreenFrame] = []
        let inbox = try XCTUnwrap(ScreenShareInbox(path: path, onFrame: { frames.append($0); got.fulfill() }, onEnd: {}))
        defer { inbox.stop(); unlink(path) }
        let socket = try XCTUnwrap(SocketConnection(path: path))
        XCTAssertTrue(socket.open())
        defer { socket.close(error: nil) }

        XCTAssertTrue(SampleUploader(connection: socket).send(sample: try sample(width: 1920, height: 1080)))
        wait(for: [got], timeout: 5)
        XCTAssertEqual(frames.first?.image.width, 960)
        XCTAssertEqual(frames.first?.image.height, 540)
        XCTAssertEqual(frames.first?.orientation, 1)
    }

    func testAClosedSocketLetsTheNextFrameThrough() throws {
        let path = "/tmp/gryt-screen-closed-\(getpid())"
        let inbox = try XCTUnwrap(ScreenShareInbox(path: path, onFrame: { _ in }, onEnd: {}))
        defer { inbox.stop(); unlink(path) }
        let socket = try XCTUnwrap(SocketConnection(path: path))
        XCTAssertTrue(socket.open())
        socket.close(error: nil)
        let uploader = SampleUploader(connection: socket)
        XCTAssertTrue(uploader.send(sample: try sample(width: 64, height: 64)))
        let deadline = Date().addingTimeInterval(2)
        var again = false
        while !again, Date() < deadline {
            usleep(10_000)
            again = uploader.send(sample: try sample(width: 64, height: 64))
        }
        XCTAssertTrue(again, "a frame written to a closed socket kept the uploader busy for good")
    }

    func testAPathTooLongForAUnixSocketIsRefused() {
        XCTAssertNil(SocketConnection(path: "/tmp/" + String(repeating: "a", count: 120)))
    }

    private func sample(width: Int, height: Int) throws -> CMSampleBuffer {
        var pixels: CVPixelBuffer?
        XCTAssertEqual(CVPixelBufferCreate(nil, width, height, kCVPixelFormatType_32BGRA, nil, &pixels), kCVReturnSuccess)
        let buffer = try XCTUnwrap(pixels)
        var format: CMVideoFormatDescription?
        CMVideoFormatDescriptionCreateForImageBuffer(allocator: nil, imageBuffer: buffer, formatDescriptionOut: &format)
        var timing = CMSampleTimingInfo(duration: .invalid, presentationTimeStamp: .zero, decodeTimeStamp: .invalid)
        var sample: CMSampleBuffer?
        CMSampleBufferCreateReadyWithImageBuffer(allocator: nil, imageBuffer: buffer, formatDescription: try XCTUnwrap(format), sampleTiming: &timing, sampleBufferOut: &sample)
        return try XCTUnwrap(sample)
    }
}
