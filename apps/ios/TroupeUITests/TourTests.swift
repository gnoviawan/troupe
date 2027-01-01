import UIKit
import XCTest

/// Walks through the app the way a person would and looks at what must hold on every iPhone: the page
/// starts under the clock, ends above the home indicator, and the sheet follows the finger.
///
/// With WALK_DIR set it writes pictures there and waits for the film to run (ci/walk.sh).
final class TourTests: XCTestCase {
    private let app = XCUIApplication()
    /// The first and the last row of the list. What stands in the header is there wherever the list is.
    private let first = "Clean up the build cache"
    private let last = "Chat number 40"
    private let folder = ProcessInfo.processInfo.environment["WALK_DIR"].map { URL(fileURLWithPath: $0) }

    override func setUp() {
        continueAfterFailure = false
    }

    func testTour() throws {
        start()
        theme("Dark", over: "Light")
        startFilm()
        try walk("dark")
        theme("Light", over: "Dark")
        try walk("light")
        try window()
    }

    private func start() {
        app.launchArguments = ["-tour"]
        app.launch()
        XCTAssertTrue(part(first).waitForExistence(timeout: 60), "The first page did not come up")
        rest(2)
    }

    /// The app starts in the theme of the phone. Its button names the theme it leads to.
    private func theme(_ name: String, over other: String) {
        if part("\(name) theme").exists { part("\(name) theme").tap() }
        XCTAssertTrue(appears(part("\(other) theme")), "The page is not in the \(name) theme")
        rest(1)
    }

    /// Here and not at the end of the walk: a walk that fails is worth seeing too, and the app is still open.
    override func tearDown() {
        endFilm()
    }

    private func walk(_ theme: String) throws {
        let page = app.windows.firstMatch
        let height = page.frame.height
        XCTAssertGreaterThan(part("On this iPhone").frame.minY, 54, "The header stands under the clock")
        try picture("\(theme)-1-top")

        page.swipeUp(velocity: .slow)
        rest(1)
        try picture("\(theme)-2-parts")
        page.swipeUp(velocity: .slow)
        rest(1)
        try picture("\(theme)-3-parts")
        XCTAssertTrue(swipe(until: part(last)) { page.swipeUp(velocity: .fast) }, "The list did not reach its end in 15 swipes, in view: \(inView())")
        XCTAssertLessThanOrEqual(part(last).frame.maxY, height - 34, "The last row stands under the home indicator")
        try picture("\(theme)-4-end")
        XCTAssertTrue(swipe(until: part(first)) { page.swipeDown(velocity: .fast) }, "The list did not get back to its start in 15 swipes, in view: \(inView())")

        part("Open the sheet").tap()
        let search = part("Search projects")
        XCTAssertTrue(appears(search), "The sheet did not open")
        covered(first, "On this iPhone", "Open the sheet")
        try picture("\(theme)-5-sheet")

        // A short pull comes back.
        let open = search.frame.minY
        pull(from: open - 30, by: 50)
        XCTAssertTrue(settled(search), "A short pull closed the sheet")
        XCTAssertEqual(search.frame.minY, open, accuracy: 1, "The sheet did not come back to its place")

        // The body scrolls on its own.
        let inBody = part("Archived project 3")
        let before = inBody.frame.minY
        drag(from: height * 0.85, to: height * 0.55)
        XCTAssertTrue(settled(inBody), "The row that was scrolled is gone")
        XCTAssertLessThan(inBody.frame.minY, before - 100, "The list in the sheet did not scroll")
        XCTAssertEqual(search.frame.minY, open, accuracy: 1, "Scrolling the list moved the sheet")
        drag(from: height * 0.55, to: height * 0.85)
        rest(1)

        part("~/code/api-server").tap()
        XCTAssertTrue(appears(part("New chat here")), "The project did not open")
        try picture("\(theme)-6-pushed")
        // A question over the sheet: now the sheet is what lies beneath.
        part("Remove the project").tap()
        XCTAssertTrue(appears(part("Remove it from the list?")), "The question did not come up")
        covered("New chat here", "Ask before edits", first)
        try picture("\(theme)-6-question")
        part("Cancel").tap()
        XCTAssertTrue(appears(part("New chat here")), "The sheet did not come back from under the question")
        covered(first)
        part("Back").tap()
        XCTAssertTrue(appears(search), "Back did not lead to the list")

        search.tap()
        // The lesson about sliding over the letters, if ci/walk.sh could not switch it off.
        let lesson = app.buttons["Continue"]
        if lesson.waitForExistence(timeout: 1.5) { lesson.tap() }
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), "The keyboard did not come up")
        XCTAssertTrue(settled(search), "The sheet did not come to rest above the keyboard")
        try picture("\(theme)-7-typing")
        app.typeText("docs")
        XCTAssertTrue(part("~/code/api-server").waitForNonExistence(timeout: 5), "The search left a project that does not fit")
        XCTAssertTrue(appears(part("~/code/docs-site")), "The search lost the project that fits")
        try picture("\(theme)-8-found")

        // A long pull closes it.
        pull(from: search.frame.minY - 30, by: 260)
        XCTAssertTrue(search.waitForNonExistence(timeout: 5), "A long pull did not close the sheet")
        rest(1)
        XCTAssertTrue(part(first).exists && part("Open the sheet").exists, "The page did not come back from under the sheet")
        try picture("\(theme)-9-closed")
    }

    /// A sheet in a window of its own, and the swipe from the edge that goes back.
    private func window() throws {
        // The app is light and the phone is dark: the keyboard goes with the app.
        XCUIDevice.shared.appearance = .dark
        // From the start of the list, wherever the walk left it.
        start()
        theme("Light", over: "Dark")
        let page = app.windows.firstMatch
        let button = part("Sheet in a window")
        // No swipe: a list that was thrown glides on for seconds after it seems still, and a touch then only stops it.
        for _ in 0 ..< 15 where !inReach(button) {
            drag(from: page.frame.height * 0.7, to: page.frame.height * 0.5)
            rest(0.5)
        }
        XCTAssertTrue(inReach(button), "The button for the sheet in a window is not in reach, in view: \(inView())")
        button.tap()
        // The dialog can stand in a window of its own.
        let row = part("Bahasa Indonesia", in: app)
        XCTAssertTrue(appears(row), "The sheet in a window did not open")
        covered("On this iPhone", "Open the sheet", "Sheet in a window")
        try picture("window-1-open")
        XCTAssertLessThanOrEqual(part("Deutsch", in: app).frame.maxY, page.frame.height - 34, "Its last row stands under the home indicator")
        swipeBack()
        XCTAssertTrue(row.waitForNonExistence(timeout: 5), "The swipe from the edge did not close the sheet in a window")
        rest(1)

        // Such a window gets no room for the keyboard by itself; the sheet has to stand above it.
        button.tap()
        let search = part("Search languages", in: app)
        XCTAssertTrue(appears(search), "The sheet in a window did not open again")
        search.tap()
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(appears(keyboard), "The keyboard did not come up in the sheet in a window")
        XCTAssertTrue(settled(search), "The sheet in a window did not come to rest above the keyboard")
        try picture("window-2-typing")
        XCTAssertGreaterThan(brightness(of: keyboard), 0.6, "The keyboard is dark in a light app")
        let found = part("Deutsch", in: app)
        XCTAssertLessThanOrEqual(found.frame.maxY, keyboard.frame.minY, "The last row stands behind the keyboard")
        app.typeText("deu")
        XCTAssertTrue(row.waitForNonExistence(timeout: 5), "What was typed did not reach the field")
        XCTAssertTrue(settled(found), "The row that was looked for is not there")
        try picture("window-3-found")
        XCTAssertLessThanOrEqual(found.frame.maxY, keyboard.frame.minY, "The row that was found stands behind the keyboard")
        XCTAssertLessThan(search.frame.maxY, found.frame.minY + 1, "The field and the row cover each other")
        swipeBack(at: 0.3)
        XCTAssertTrue(search.waitForNonExistence(timeout: 5), "The swipe from the edge did not close the sheet above the keyboard")
        XCTAssertTrue(keyboard.waitForNonExistence(timeout: 5), "The keyboard stayed after its sheet had gone")
        rest(1)

        part("Open the sheet").tap()
        XCTAssertTrue(appears(part("Search projects")), "The sheet did not open")
        part("~/code/api-server").tap()
        XCTAssertTrue(appears(part("New chat here")), "The project did not open")
        swipeBack()
        XCTAssertTrue(appears(part("Search projects")), "The swipe from the edge did not go back to the list")
        try picture("window-4-back")
    }

    /// What VoiceOver reads is what this test finds, so it may find nothing of what lies under a sheet.
    private func covered(_ rows: String...) {
        for words in rows {
            XCTAssertTrue(part(words, in: app).waitForNonExistence(timeout: 3), "VoiceOver still reaches \"\(words)\" under the sheet")
        }
    }

    /// From 0, black, to 1, white: the mean of all that is drawn there.
    private func brightness(of part: XCUIElement) -> CGFloat {
        guard let image = part.screenshot().image.cgImage else { return -1 }
        var pixel: [UInt8] = [0, 0, 0, 0]
        let space = CGColorSpaceCreateDeviceRGB()
        let canvas = CGContext(data: &pixel, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        canvas?.interpolationQuality = .medium
        canvas?.draw(image, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        return CGFloat(Int(pixel[0]) + Int(pixel[1]) + Int(pixel[2])) / 765
    }

    /// How far one swipe throws the list depends on how fast the Mac is, so this looks after each one. [row] is the
    /// first or the last one; the last swipe takes it, which can be half in view, to the edge of the list.
    private func swipe(until row: XCUIElement, by one: () -> Void) -> Bool {
        for _ in 0 ..< 15 where !row.exists { one() }
        guard row.exists else { return false }
        one()
        return settled(row)
    }

    /// Whether [row] comes and then stands still, so a finger finds it.
    private func appears(_ row: XCUIElement) -> Bool {
        row.waitForExistence(timeout: 10) && settled(row)
    }

    /// Whether [row] is there and stands still.
    private func settled(_ row: XCUIElement) -> Bool {
        for _ in 0 ..< 20 where row.exists {
            let before = row.frame
            rest(0.5)
            if row.exists, row.frame == before { return true }
        }
        return false
    }

    /// Whether all of [row] stands between the header and the home indicator.
    private func inReach(_ row: XCUIElement) -> Bool {
        row.exists && row.frame.minY > 130 && row.frame.maxY < app.windows.firstMatch.frame.height - 60
    }

    /// What the page says now, for the words of a failure.
    private func inView() -> String {
        func words(_ part: XCUIElementSnapshot) -> [String] { [part.label].filter { !$0.isEmpty } + part.children.flatMap { words($0) } }
        guard let page = try? app.windows.firstMatch.snapshot() else { return "nothing" }
        return words(page).joined(separator: " | ")
    }

    /// [height] is where the finger is, as a part of the page: a keyboard takes the touches on it.
    private func swipeBack(at height: CGFloat = 0.7) {
        let page = app.windows.firstMatch
        page.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: height))
            .press(forDuration: 0.02, thenDragTo: page.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: height)), withVelocity: .fast, thenHoldForDuration: 0)
    }

    /// Whatever says [words], first. Compose joins the words of a row into one label.
    private func part(_ words: String, in place: XCUIElement? = nil) -> XCUIElement {
        (place ?? app.windows.firstMatch).descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", words)).firstMatch
    }

    private func pull(from y: CGFloat, by distance: CGFloat) {
        drag(from: y, to: y + distance)
    }

    /// Slow, and still at the end, so nothing is thrown.
    private func drag(from: CGFloat, to: CGFloat) {
        let page = app.windows.firstMatch
        let corner = page.coordinate(withNormalizedOffset: .zero)
        let x = page.frame.width / 2
        corner.withOffset(CGVector(dx: x, dy: from))
            .press(forDuration: 0.05, thenDragTo: corner.withOffset(CGVector(dx: x, dy: to)), withVelocity: 300, thenHoldForDuration: 0.3)
    }

    private func picture(_ name: String) throws {
        let shot = XCUIScreen.main.screenshot()
        guard let folder else { return }
        try shot.pngRepresentation.write(to: folder.appendingPathComponent("\(name).png"))
    }

    private func startFilm() {
        guard let folder else { return }
        FileManager.default.createFile(atPath: folder.appendingPathComponent("ready").path, contents: nil)
        wait(for: "filming")
    }

    private func endFilm() {
        guard let folder else { return }
        FileManager.default.createFile(atPath: folder.appendingPathComponent("walked").path, contents: nil)
        wait(for: "filmed")
    }

    /// Until ci/walk.sh has made the file [name], but no longer than 20 seconds.
    private func wait(for name: String) {
        guard let path = folder?.appendingPathComponent(name).path else { return }
        for _ in 0 ..< 100 where !FileManager.default.fileExists(atPath: path) { rest(0.2) }
    }

    private func rest(_ seconds: TimeInterval) {
        Thread.sleep(forTimeInterval: seconds)
    }
}
