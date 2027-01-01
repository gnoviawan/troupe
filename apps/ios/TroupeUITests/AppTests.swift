import XCTest

/// The real app and a real computer (e2e/app.sh): a fresh install pairs, shows the chats, and a message is
/// answered while the person watches.
///
/// Skipped without COMPUTER, the address that controls the test's computer. With WALK_DIR set it writes
/// pictures there and waits for the film to run.
final class AppTests: XCTestCase {
    private let app = XCUIApplication()
    private let folder = ProcessInfo.processInfo.environment["WALK_DIR"].map { URL(fileURLWithPath: $0) }
    private let computer = ProcessInfo.processInfo.environment["COMPUTER"]
    private var filming = false
    private var missed: [String] = []

    override func setUpWithError() throws {
        continueAfterFailure = true
        try XCTSkipIf(computer == nil, "There is no computer to connect to")
    }

    /// Before testWalk, by name: how long a cold start takes until the app answers a finger.
    func testLaunch() {
        measure(metrics: [XCTApplicationLaunchMetric(waitUntilResponsive: true)]) {
            XCUIApplication().launch()
        }
    }

    func testWalk() throws {
        try control("/tour/seed?stage=full")
        try seeded()

        #if !DEBUG
        // The app that people get does not know the tour.
        app.launchArguments = ["-tour"]
        #endif
        app.launch()
        try need("Pair with a code instead", within: 60)
        rest(1)
        startFilm()
        rest(1)
        try picture("1-welcome")
        try pair()
        step("home") {
            try need("Clean up the build cache, ", within: 30)
            rest(2)
            try picture("5-home")
            app.swipeUp(velocity: .slow)
            rest(1)
            try picture("6-home-down")
            app.swipeDown(velocity: .fast)
            rest(1)
        }
        step("chat") {
            try press("Add dark mode to settings, ")
            try need("Settings has a theme switch", within: 20)
            rest(2)
            try picture("7-chat")
            try press("Message")
            rest(1)
            try picture("8-typing")
            app.typeText("How does it follow the phone?")
            rest(0.5)
            try press("Send message")
            try need("has three places", within: 30)
            try picture("9-answering")
            try need("at sunset too", within: 60)
            rest(2)
            try picture("10-answered")
            swipeBack()
            try need("Search chats")
            rest(2)
            try picture("11-home-again")
        }
        step("under") {
            try press("Add dark mode to settings, ")
            try need("at sunset too", within: 20)
            rest(1)
            // The menu of a message.
            part("at sunset too").coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).press(forDuration: 1)
            try need("Copy as Markdown")
            try covered("Chat menu")
            // The answer is taller than the page, and the menu keeps out from behind the clock all the same.
            let first = app.windows.firstMatch.descendants(matching: .any).matching(NSPredicate(format: "label == %@", "Copy")).firstMatch
            XCTAssertGreaterThan(first.frame.minY, 60)
            try picture("10-message-menu")
            swipeBack()
            try need("Chat menu")
            rest(1)
            // The sheet of the models, from the open composer.
            try press("Message")
            try press("Model, ")
            try need("More agents")
            try covered("Chat menu")
            swipeBack()
            try need("Chat menu")
            rest(1)
            swipeBack()
            try need("Search chats")
        }
        step("attach") {
            try press("Add dark mode to settings, ")
            try need("at sunset too", within: 20)
            try press("Add to chat")
            try need("Files on this phone")
            rest(1)
            try picture("16-add")
            try press("Photos")
            // The photo of the walk is the last one added, and the system shows that one first.
            try touch(app.images, "identifier == %@", "PXGGridLayout-Info", within: 20) { try picture("17-photos") }
            rest(2)
            try press("Add to chat")
            try press("Files on this phone")
            let sendsFile = try pickFile("walk-notes")
            rest(2)
            try press("Message")
            app.typeText("What did I send?")
            rest(0.5)
            try picture("19-attached")
            try press("Send message")
            // What the agent on the computer got: a JPEG by its first bytes, and the words of the file.
            try need("that begins with ffd8ff", within: 30)
            if sendsFile { try need("Dark mode follows the phone.") }
            rest(2)
            try picture("20-sent")
            try press("Back")
            try need("Search chats")
        }
        step("keep") {
            // Opened afresh, the chat stands at its end without the keyboard, which pushes the picture under the bar.
            try press("Add dark mode to settings, ")
            try need("What did I send?", within: 20)
            rest(1)
            try touch(app.descendants(matching: .any), "label BEGINSWITH %@", "Image")
            try need("Save")
            rest(1)
            try picture("21-viewer")
            try press("Save")
            // The question of iOS stands on its first screen, not in the app.
            try touch(XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons, "label == %@", "Allow") { try picture("22-may-add") }
            try need("Saved to your device", within: 10)
            try picture("23-saved")
            try press("Share")
            let sheet = app.otherElements["ActivityListView"]
            guard sheet.waitForExistence(timeout: 15) else { throw Missing(words: "The share sheet") }
            rest(1)
            try picture("24-share")
            // It has no button to close it here: a touch beside it does.
            app.windows.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.25)).tap()
            guard sheet.waitForNonExistence(timeout: 10) else { throw Missing(words: "The viewer behind the share sheet") }
            rest(1)
            try press("Close")
            try press("Back")
            try need("Search chats")
        }
        step("voice-page") {
            try press("Add dark mode to settings, ")
            try need("at sunset too", within: 20)
            try press("Dictate")
            // iOS asks for the microphone, then for turning speech into text.
            let phone = XCUIApplication(bundleIdentifier: "com.apple.springboard").buttons
            try touch(phone, "label == %@", "Allow") { try picture("25-may-listen") }
            rest(1)
            try touch(phone, "label == %@", "Allow") { try picture("26-may-write") }
            // This proves the questions and the page, and not that a word is understood: the Mac has nobody who
            // speaks. That is for a real iPhone.
            try need("Cancel dictation")
            rest(2)
            try picture("27-dictating")
            try press("Cancel dictation")
            try press("Back")

            try press("Settings")
            try need("This phone")
            _ = find("Dictation, ")
            try press("Dictation, ")
            try need("Dictation language")
            try press("More languages")
            rest(1)
            try picture("28-languages")
            try press("Search languages")
            app.typeText("indones")
            try need("Indonesian")
            rest(1)
            try picture("29-found")
            try press("Indonesian")
            rest(1)
            try need("Dictation, Indonesian")
            try picture("30-picked")
            try press("Back")
            try need("Search chats")
        }
        step("play") {
            try press("Add dark mode to settings, ")
            try need("at sunset too", within: 20)
            try press("Message")
            app.typeText("Show me a film of it")
            rest(0.5)
            try press("Send message")
            // The computer makes the film first, next to a simulator that is being filmed itself.
            try need("Video: The switch", within: 120)
            try need("Audio: The sound", within: 20)
            rest(2)
            try picture("31-media")

            let sound = part("Audio: The sound")
            sound.coordinate(withNormalizedOffset: CGVector(dx: 0.05, dy: 0.5)).tap()
            try says("Playing", sound)
            rest(1)
            try picture("32-sound")
            // The waves are the middle of the row. From here the 20 seconds end soon, and from the start they do not.
            drag(sound, from: 0.3, to: 0.7)
            rest(0.5)
            try picture("33-sound-further")
            try says("Paused", sound, within: 9)

            try press("Video: The switch")
            try need("Pause", within: 20)
            let place = part("Position")
            guard place.waitForExistence(timeout: 20) else { throw Missing(words: "Position") }
            rest(1)
            try picture("34-film")
            try press("Pause")
            try need("Play")
            drag(place, from: 0.1, to: 0.82)
            try need("0:16 / 0:20", within: 3)
            rest(1)
            // The film counts its own seconds, so the picture shows where the player is.
            try picture("35-film-further")
            // Its last four seconds, and not all twenty.
            try press("Play")
            try need("Pause")
            try need("0:20 / 0:20", within: 9)
            try need("Play")
            try press("Close")
            try press("Back")
            try need("Search chats")
        }
        step("draft") {
            try press("Add dark mode to settings, ")
            try press("Message")
            app.typeText("And at dawn")
            rest(0.5)
            swipeBack()
            try need("Search chats")
            rest(1)
            try press("Add dark mode to settings, ")
            let draft = app.textViews.matching(NSPredicate(format: "value CONTAINS %@", "And at dawn")).firstMatch
            guard draft.waitForExistence(timeout: 10) else { throw Missing(words: "the draft") }
            rest(1)
            try picture("11-draft-kept")
            swipeBack()
            try need("Search chats")
        }
        step("light") {
            try press("Settings")
            try need("This phone")
            rest(1)
            try picture("12-settings")
            _ = find("Appearance")
            try press("Appearance")
            try need("Same as the phone")
            try covered("This phone")
            rest(1)
            try press("Light")
            rest(1.5)
            try picture("13-settings-light")
            try press("Back")
            try need("Search chats")
            rest(1.5)
            try picture("14-home-light")
        }
        step("chat-light") {
            try press("Add dark mode to settings, ")
            try need("at sunset too", within: 20)
            rest(2)
            try picture("15-chat-light")
            rest(1)
        }
        // A picture that would take more memory than the phone gives an app.
        step("too large") {
            try press("Message")
            app.typeText("Draw me a map of all pages.")
            rest(0.5)
            try press("Send message")
            try need("The map is too large to show here", within: 30)
            rest(1)
            try picture("16-too-large")
            try press("The map is too large to show here")
            try need("Close")
            rest(1)
            try picture("17-too-large-open")
            try press("Close")
            try need("Chat menu")
            rest(1)
        }
        XCTAssertEqual(missed, [])
    }

    private func pair() throws {
        try press("I run my own server")
        try need("Allow plain LAN connections")
        rest(1)
        try press("Allow plain LAN connections")
        rest(1)
        try picture("2-plain-lan")
        try press("Back")
        rest(1)

        try press("Pair with a code instead")
        rest(1)
        // A simulator has no camera, so the page has to say that and lead on.
        try press("Scan a QR code instead")
        try need("This phone has no camera")
        rest(1)
        try picture("3-no-camera")
        try press("Enter a code instead")
        rest(1)
        try press("Paste a link or code")
        try app.typeText(XCTUnwrap(control("/pair")["link"] as? String))
        rest(1)
        try picture("3-pair")
        try press("Connect")
        try need("is connected", within: 60)
        rest(1.5)
        try picture("4-connected")
        try press("Open chats")
    }

    /// A part of the walk. One that fails leaves its picture and what was on the screen, and the walk goes on from Home.
    private func step(_ name: String, _ walk: () throws -> Void) {
        do {
            try walk()
        } catch {
            missed.append("\(name): \(error)")
            keepFailure(name)
            app.launch()
            try? home()
        }
    }

    /// Every main screen, dark and light, for a run by hand (SCREENS). The pictures have the names of those that the
    /// `tour-*` flows of apps/android/e2e take of the same data, so the two can lie side by side.
    func testScreens() throws {
        try XCTSkipIf(ProcessInfo.processInfo.environment["SCREENS"] != "YES", "Not asked for")
        try control("/tour/seed?stage=full")
        try seeded()
        app.launch()
        try need("Pair with a code instead", within: 60)
        try pair()
        try settings("Appearance")
        try press("System")
        for (name, open) in screens {
            XCUIDevice.shared.appearance = .dark
            app.launch()
            do {
                try open()
                rest(1.5)
                try picture("\(name)-dark")
                XCUIDevice.shared.appearance = .light
                rest(1.5)
                try picture("\(name)-light")
            } catch {
                missed.append("\(name): \(error)")
                keepFailure(name)
            }
        }
        leave("pictured")
        XCTAssertEqual(missed, [])
    }

    private var screens: [(String, () throws -> Void)] {
        [
            ("home-a-now", { try self.home() }),
            ("home-scope", { try self.home(); try self.press(". Change"); try self.need("Show") }),
            ("home-search", { try self.home(); try self.press("Search chats"); self.app.typeText("claude") }),
            ("home-hold", { try self.home(); self.part("Add dark mode to settings, ").press(forDuration: 1); try self.need("Pin") }),
            ("c-chat", { try self.chat("Add dark mode to settings", says: "Settings has a theme switch") }),
            ("c-chat-open", { try self.chat("Add dark mode to settings", says: "Settings has a theme switch"); try self.press("Message") }),
            ("c-model", { try self.chat("Add dark mode to settings", says: "Settings has a theme switch"); try self.press("Message"); try self.press("Model, "); try self.need("More agents") }),
            ("p-skills", { try self.chat("Add dark mode to settings", says: "Settings has a theme switch"); try self.press("Add to chat"); try self.press("Skills and commands"); try self.need("/review") }),
            ("c-work", { try self.chat("Rate limit the upload route", says: "The route has no user"); try self.need("Step 3 of 6") }),
            ("c-limit", { try self.chat("Billing webhook retries", says: "The timeout starts a retry"); try self.need("Other agent") }),
            ("d-short", { try self.chat("Clean up the build cache", says: "I will remove both"); try self.need("Allow once") }),
            ("d-question", { try self.chat("Pick the footer for signup", says: "There are two because"); try self.need("Which footer should I keep?") }),
            ("d-long", { try self.extra("links"); try self.chat("Check every link on the landing page", says: "There are 46 pages"); try self.need("Allow once") }),
            ("d-plan", { try self.extra("plan"); try self.chat("Plan the upload limit", says: "The route has no user"); try self.need("Start with this plan?") }),
            ("d-form", { try self.extra("form"); try self.chat("Give the login test a database", says: "It waits 200 ms"); try self.need("Database name") }),
            ("c1-open", { try self.home(); try self.press("Start a task"); try self.need(", change") }),
            ("p-add", { try self.home(); try self.press("Start a task"); try self.press("Add to chat"); try self.need("Troupe tools") }),
            ("t-files", { try self.project("troupe-web"); try self.press("Files"); try self.need("in the commit") }),
            ("t-files-all", { try self.project("troupe-web"); try self.press("Files"); try self.press("All files"); try self.need("README.md, file") }),
            ("t-git", { try self.project("troupe-web"); try self.press("GitHub"); try self.need("Add dark mode to settings") }),
            ("t-term", { try self.project("troupe-web"); try self.press("Terminal") }),
            ("s-root", { try self.settings() }),
            ("s-agents", { try self.settings("Agents"); try self.need("Claude Code") }),
            ("s-accounts", { try self.settings("Accounts and usage"); try self.need("Add an account") }),
            ("s-subs", { try self.settings("Subagents"); try self.need("Working at once") }),
            ("s-conns", { try self.settings("Connectors"); try self.need("Linear") }),
            ("s-devices", { try self.settings("Devices"); try self.need("Who can open this computer") }),
            ("s-pcs", { try self.settings("Studio"); try self.need("Add a computer") }),
        ]
    }

    /// Here and not at the end of the walk: a walk that fails is worth seeing too, and the app is still open.
    override func tearDown() {
        // Not `hasSucceeded`, which is false until the test has ended.
        if testRun?.totalFailureCount != 0 { keepFailure("end") }
        guard filming else { return }
        leave("walked")
        wait(for: "filmed")
    }

    // MARK: The computer

    /// Asks the computer of the test for something, and gives what it answers.
    @discardableResult
    private func control(_ path: String) throws -> [String: Any] {
        var request = try URLRequest(url: XCTUnwrap(URL(string: "\(computer ?? "")\(path)")))
        request.httpMethod = "POST"
        var answer: Result<Data, Error> = .failure(URLError(.timedOut))
        let answered = expectation(description: path)
        URLSession.shared.dataTask(with: request) { data, _, error in
            answer = data.map { .success($0) } ?? .failure(error ?? URLError(.unknown))
            answered.fulfill()
        }.resume()
        wait(for: [answered], timeout: 40)
        return try JSONSerialization.jsonObject(with: answer.get()) as? [String: Any] ?? [:]
    }

    /// Until the chats asked for are on the computer.
    private func seeded() throws {
        for _ in 0 ..< 90 {
            let state = try control("/tour/state")
            if state["busy"] as? Bool != true {
                XCTAssertNil(state["error"] as? String)
                return
            }
            rest(1)
        }
        XCTFail("The chats were not ready in time")
    }

    // MARK: The app

    /// Whatever says [words], first. Compose joins the words of a row into one label.
    private func part(_ words: String) -> XCUIElement {
        app.windows.firstMatch.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", words)).firstMatch
    }

    private struct Missing: Error {
        let words: String
    }

    private func need(_ words: String, within seconds: TimeInterval = 6) throws {
        guard part(words).waitForExistence(timeout: seconds) else { throw Missing(words: words) }
    }

    private func says(_ state: String, _ one: XCUIElement, within seconds: TimeInterval = 10) throws {
        let there = expectation(for: NSPredicate(format: "value CONTAINS %@", state), evaluatedWith: one)
        guard XCTWaiter().wait(for: [there], timeout: seconds) == .completed else { throw Missing(words: "\(state), but \(one.value ?? "nothing")") }
    }

    private func drag(_ one: XCUIElement, from: Double, to: Double) {
        one.coordinate(withNormalizedOffset: CGVector(dx: from, dy: 0.5))
            .press(forDuration: 0.05, thenDragTo: one.coordinate(withNormalizedOffset: CGVector(dx: to, dy: 0.5)), withVelocity: .slow, thenHoldForDuration: 0.3)
    }

    /// What VoiceOver reads is what this test finds, so it may find nothing of what lies under a sheet.
    private func covered(_ words: String) throws {
        guard part(words).waitForNonExistence(timeout: 3) else { throw Missing(words: "a cover over \"\(words)\"") }
    }

    /// Puts a finger on what is called [words], or else on what says them. Its place and not the element, since
    /// words inside of a field or a button take no touch of their own.
    private func press(_ words: String) throws {
        try need(words)
        rest(0.3)
        let named = app.windows.firstMatch.descendants(matching: .any).matching(NSPredicate(format: "label == %@", words)).firstMatch
        (named.exists ? named : part(words)).coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
    }

    /// Touches the first of [kind] that fits, on a page of the system. Its place and not the element, as in `press`.
    private func touch(_ kind: XCUIElementQuery, _ fits: String, _ words: String, within seconds: TimeInterval = 6, seen: () throws -> Void = {}) throws {
        let one = kind.matching(NSPredicate(format: fits, words)).firstMatch
        guard one.waitForExistence(timeout: seconds) else { throw Missing(words: words) }
        rest(1)
        try seen()
        one.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
    }

    /// In the system's document picker, which opens on the files used last or on the place looked at last. False when it
    /// takes the tap and stays: app.sh then looks into the log of iOS whether that is the simulator's fault.
    private func pickFile(_ name: String) throws -> Bool {
        let file = app.cells.matching(NSPredicate(format: "label BEGINSWITH %@", name)).firstMatch
        if !file.waitForExistence(timeout: 10) {
            try touch(app.buttons, "label == %@", "Browse")
            if !file.waitForExistence(timeout: 3) { try touch(app.cells, "label CONTAINS %@", "On My iPhone") }
        }
        try touch(app.cells, "label BEGINSWITH %@", name) { try picture("18-files") }
        if file.waitForNonExistence(timeout: 30) { return true }
        leave("no-file")
        try touch(app.buttons, "label == %@", "Cancel")
        return false
    }

    /// Scrolls down to it.
    private func find(_ words: String) -> XCUIElement {
        let found = part(words)
        let height = app.windows.firstMatch.frame.height
        for _ in 0 ..< 8 where !found.exists || found.frame.maxY > height - 60 { app.swipeUp(velocity: .slow) }
        return found
    }

    private func swipeBack() {
        let page = app.windows.firstMatch
        page.coordinate(withNormalizedOffset: CGVector(dx: 0, dy: 0.5))
            .press(forDuration: 0.02, thenDragTo: page.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.5)), withVelocity: .default, thenHoldForDuration: 0)
    }

    // MARK: A screen for its picture

    /// Home, once the app has its computer. A cold start can come back on the chat that was open last.
    private func home() throws {
        let chat = part("Chat menu")
        for _ in 0 ..< 40 where !part("Search chats").exists && !chat.exists { rest(0.5) }
        if chat.exists { try press("Back") }
        try need("Clean up the build cache, ")
        rest(1)
    }

    /// One more chat on the computer, which Home is drawn without.
    private func extra(_ id: String) throws {
        try control("/tour/chat?id=\(id)")
        try seeded()
    }

    private func chat(_ title: String, says words: String) throws {
        try home()
        for _ in 0 ..< 5 where !part("\(title), ").exists { app.swipeUp(velocity: .slow) }
        try press("\(title), ")
        try need(words)
    }

    private func project(_ name: String) throws {
        try home()
        try press(". Change")
        try need("Show")
        try press("\(name),")
        try need("\(name). ")
    }

    private func settings(_ page: String? = nil) throws {
        try home()
        try press("Settings")
        try need("This phone")
        guard let page else { return }
        rest(0.5)
        _ = find(page)
        try press(page)
    }

    // MARK: The film

    private func picture(_ name: String) throws {
        let shot = XCUIScreen.main.screenshot()
        guard let folder else { return }
        try shot.pngRepresentation.write(to: folder.appendingPathComponent("\(name).png"))
    }

    /// `failed-<name>`: the screen, and every element on it.
    private func keepFailure(_ name: String) {
        try? picture("failed-\(name)")
        guard let folder else { return }
        try? app.debugDescription.write(to: folder.appendingPathComponent("failed-\(name).txt"), atomically: true, encoding: .utf8)
    }

    /// Tells e2e/app.sh how far this is.
    private func leave(_ name: String) {
        guard let folder else { return }
        FileManager.default.createFile(atPath: folder.appendingPathComponent(name).path, contents: nil)
    }

    private func startFilm() {
        guard folder != nil else { return }
        filming = true
        leave("ready")
        wait(for: "filming")
    }

    /// Until e2e/app.sh has made the file [name], but no longer than 20 seconds.
    private func wait(for name: String) {
        guard let path = folder?.appendingPathComponent(name).path else { return }
        for _ in 0 ..< 100 where !FileManager.default.fileExists(atPath: path) { rest(0.2) }
    }

    private func rest(_ seconds: TimeInterval) {
        Thread.sleep(forTimeInterval: seconds)
    }
}
