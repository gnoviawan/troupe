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

    override func setUpWithError() throws {
        continueAfterFailure = false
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

        app.launch()
        see("Pair with a code instead", "Welcome did not come up", within: 60)
        rest(1)
        startFilm()
        rest(1)
        try picture("1-welcome")

        tap("I run my own server")
        see("Allow plain LAN connections", "Settings did not open")
        rest(1)
        tap("Allow plain LAN connections")
        rest(1)
        try picture("2-plain-lan")
        tap("Back")
        rest(1)

        tap("Pair with a code instead")
        see("Paste a link or code", "The pairing page did not open")
        rest(1)
        tap("Paste a link or code")
        let link = try XCTUnwrap(control("/pair")["link"] as? String)
        app.typeText(link)
        rest(1)
        try picture("3-pair")
        tap("Connect")
        see("is connected", "The computer did not connect", within: 60)
        rest(1.5)
        try picture("4-connected")

        tap("Open chats")
        see("Clean up the build cache, ", "Home did not show the chats", within: 30)
        rest(2)
        try picture("5-home")
        app.swipeUp(velocity: .slow)
        rest(1)
        try picture("6-home-down")
        app.swipeDown(velocity: .fast)
        rest(1)

        tap("Add dark mode to settings, ")
        see("Settings has a theme switch", "The chat did not open", within: 20)
        rest(2)
        try picture("7-chat")

        tap("Message")
        rest(1)
        try picture("8-typing")
        app.typeText("How does it follow the phone?")
        rest(0.5)
        tap("Send message")
        see("has three places", "The answer did not begin", within: 30)
        try picture("9-answering")
        see("at sunset too", "The answer did not end", within: 60)
        rest(2)
        try picture("10-answered")

        swipeBack()
        see("Search chats", "The swipe from the edge did not lead to Home")
        rest(2)
        try picture("11-home-again")

        tap("Settings")
        see("This phone", "Settings did not open")
        rest(1)
        try picture("12-settings")
        find("Appearance").tap()
        see("Same as the phone", "The themes did not open")
        rest(1)
        tap("Light")
        rest(1.5)
        try picture("13-settings-light")
        tap("Back")
        see("Search chats", "Back did not lead to Home")
        rest(1.5)
        try picture("14-home-light")
        tap("Add dark mode to settings, ")
        see("at sunset too", "The chat did not open again", within: 20)
        rest(2)
        try picture("15-chat-light")
        rest(1)
    }

    /// After testWalk, by name, which has paired: every main screen, dark and light. The pictures have the names of
    /// those that the `tour-*` flows of apps/android/e2e take of the same data, so the two can lie side by side.
    func testWalkedScreens() throws {
        app.launch()
        try settings("Appearance")
        try press("System")
        var missed: [String] = []
        for theme in ["dark", "light"] {
            XCUIDevice.shared.appearance = theme == "dark" ? .dark : .light
            for (name, open) in screens {
                app.launch()
                do {
                    try open()
                    rest(1.5)
                    try picture("\(name)-\(theme)")
                } catch let missing as Missing {
                    missed.append("\(name)-\(theme): no \(missing.words)")
                    try picture("\(name)-\(theme)-missed")
                }
            }
        }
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
            ("c-model", { try self.chat("Add dark mode to settings", says: "Settings has a theme switch"); try self.press("Message"); try self.press("Claude Code"); try self.need("More agents") }),
            ("p-skills", { try self.chat("Add dark mode to settings", says: "Settings has a theme switch"); try self.press("Add to chat"); try self.press("Skills and commands"); try self.need("/review") }),
            ("c-work", { try self.chat("Rate limit the upload route", says: "The route has no user"); try self.need("Step 3 of 6") }),
            ("c-limit", { try self.chat("Billing webhook retries", says: "The timeout starts a retry"); try self.need("Other agent") }),
            ("d-short", { try self.chat("Clean up the build cache", says: "I will remove both"); try self.need("Allow once") }),
            ("d-question", { try self.chat("Pick the footer for signup", says: "There are two because"); try self.need("Which footer should I keep?") }),
            ("d-long", { try self.chat("Check every link on the landing page", says: "There are 46 pages"); try self.need("Allow once") }),
            ("d-plan", { try self.chat("Plan the upload limit", says: "The route has no user"); try self.need("Start with this plan?") }),
            ("d-form", { try self.chat("Give the login test a database", says: "It waits 200 ms"); try self.need("Database name") }),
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
            ("s-devices", { try self.settings("Devices"); try self.need("Full control") }),
            ("s-pcs", { try self.settings("is connected"); try self.need("Add a computer") }),
        ]
    }

    /// Here and not at the end of the walk: a walk that fails is worth seeing too, and the app is still open.
    override func tearDown() {
        guard filming, let folder else { return }
        if testRun?.hasSucceeded == false {
            try? picture("failed")
            try? app.debugDescription.write(to: folder.appendingPathComponent("failed.txt"), atomically: true, encoding: .utf8)
        }
        FileManager.default.createFile(atPath: folder.appendingPathComponent("walked").path, contents: nil)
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

    private func see(_ words: String, _ otherwise: String, within seconds: TimeInterval = 10) {
        XCTAssertTrue(part(words).waitForExistence(timeout: seconds), otherwise)
    }

    /// What is called [words], or else what says them.
    private func tap(_ words: String) {
        let named = app.windows.firstMatch.descendants(matching: .any).matching(NSPredicate(format: "label == %@", words)).firstMatch
        (named.exists ? named : part(words)).tap()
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

    private struct Missing: Error {
        let words: String
    }

    private func need(_ words: String) throws {
        guard part(words).waitForExistence(timeout: 15) else { throw Missing(words: words) }
    }

    private func press(_ words: String) throws {
        try need(words)
        rest(0.3)
        tap(words)
    }

    /// Home, once the app has its computer. A cold start can come back on the chat that was open last.
    private func home() throws {
        let chat = part("Chat menu")
        for _ in 0 ..< 60 where !part("Search chats").exists && !chat.exists { rest(0.5) }
        if chat.exists { try press("Back") }
        try need("Clean up the build cache, ")
        rest(1)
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

    private func startFilm() {
        guard let folder else { return }
        filming = true
        FileManager.default.createFile(atPath: folder.appendingPathComponent("ready").path, contents: nil)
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
