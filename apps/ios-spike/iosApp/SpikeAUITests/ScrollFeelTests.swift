import XCTest

/// Drives the gestures the scroll-feel video records: fling, pull past the top, fling past the end.
final class ScrollFeelTests: XCTestCase {
    func testScrollFeel() {
        let app = XCUIApplication()
        app.launch()
        let list = app.collectionViews.firstMatch
        XCTAssertTrue(list.waitForExistence(timeout: 20))
        pause(1.5)
        list.swipeUp(velocity: .slow)
        pause(1)
        list.swipeUp()
        pause(1)
        list.swipeDown(velocity: .fast)
        list.swipeDown(velocity: .fast)
        pause(1)
        // Pull past the top: the rubber band and the large title stretch, then settle.
        list.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25))
            .press(forDuration: 0.05, thenDragTo: list.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8)))
        pause(1.5)
        list.swipeUp(velocity: .fast)
        list.swipeUp(velocity: .fast)
        list.swipeUp(velocity: .fast)
        pause(1.5)
        list.swipeDown(velocity: .fast)
        list.swipeDown(velocity: .fast)
        pause(1)
        app.staticTexts["proj-a"].firstMatch.tap()
        pause(2.5)
        app.swipeUp()
        pause(1)
        app.swipeDown(velocity: .fast)
        pause(1.5)
    }

    private func pause(_ seconds: TimeInterval) {
        Thread.sleep(forTimeInterval: seconds)
    }
}
