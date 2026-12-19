import XCTest

/// The same gestures as SpikeAUITests, on the Compose surface (one UIView, so gestures target the window).
final class ScrollFeelTests: XCTestCase {
    func testScrollFeel() {
        let app = XCUIApplication()
        app.launch()
        let surface = app.windows.firstMatch
        XCTAssertTrue(surface.waitForExistence(timeout: 20))
        pause(3)
        surface.swipeUp(velocity: .slow)
        pause(1)
        surface.swipeUp()
        pause(1)
        surface.swipeDown(velocity: .fast)
        surface.swipeDown(velocity: .fast)
        pause(1)
        surface.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25))
            .press(forDuration: 0.05, thenDragTo: surface.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.8)))
        pause(1.5)
        surface.swipeUp(velocity: .fast)
        surface.swipeUp(velocity: .fast)
        surface.swipeUp(velocity: .fast)
        pause(1.5)
        surface.swipeDown(velocity: .fast)
        surface.swipeDown(velocity: .fast)
        pause(1)
        let row = app.staticTexts["proj-a"].firstMatch
        let accessible = row.waitForExistence(timeout: 2)
        print("K0 compose row exposed to accessibility: \(accessible)")
        if accessible {
            row.tap()
        } else {
            // No accessibility node: tap where the first row sits under the large bar.
            surface.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.26)).tap()
        }
        pause(2.5)
        surface.swipeUp()
        pause(1)
        surface.swipeDown(velocity: .fast)
        pause(1.5)
    }

    private func pause(_ seconds: TimeInterval) {
        Thread.sleep(forTimeInterval: seconds)
    }
}
