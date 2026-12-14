#if os(iOS) && !SWIFT_PACKAGE
import Gryt
import XCTest
@testable import GrytApp

final class PhotoPanTests: XCTestCase {
    func testLetterboxAndZoomLimits() {
        let page = CGSize(width: 300, height: 600)
        let fitted = CGSize(width: 300, height: 200)
        let drag = CGSize(width: -700, height: 900)
        XCTAssertEqual(photoPan(drag, fitted: fitted, zoom: 1, page: page), .zero)
        XCTAssertEqual(photoPan(drag, fitted: fitted, zoom: 2, page: page), CGSize(width: -150, height: 0))
        XCTAssertEqual(photoPan(drag, fitted: fitted, zoom: 4, page: page), CGSize(width: -450, height: 100))
    }
}
#endif
