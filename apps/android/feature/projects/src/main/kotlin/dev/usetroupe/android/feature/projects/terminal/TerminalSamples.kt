package dev.usetroupe.android.feature.projects.terminal

import dev.usetroupe.android.core.terminal.ScreenLine
import dev.usetroupe.android.core.terminal.vt.Cursor
import dev.usetroupe.android.core.terminal.vt.Line
import dev.usetroupe.android.core.terminal.vt.Term
import dev.usetroupe.android.feature.projects.shell.ProjectEntry

/**
 * The mockup's story as terminal states, for previews and screenshots: troupe-web on Studio with
 * "dev server" running vite, "tests" that exited cleanly and "migrate" that failed. Every row is
 * real ANSI output fed through the emulator, so the cells carry the colours a host would send.
 */
object TerminalSamples {
    const val PROJECT = "troupe-web"
    const val COMPUTER = "Studio"

    /** The width the sample screens are laid out at: what a 412dp phone fits at 13sp. */
    private const val COLS = 48

    private const val ESC = "\u001b["
    private const val RESET = "${ESC}0m"

    private fun grey(text: String) = "${ESC}90m$text$RESET"

    private fun green(text: String) = "${ESC}32m$text$RESET"

    private fun cyan(text: String) = "${ESC}36m$text$RESET"

    private fun yellow(text: String) = "${ESC}33m$text$RESET"

    private fun red(text: String) = "${ESC}31m$text$RESET"

    private fun bold(text: String) = "${ESC}1m$text$RESET"

    private fun vite(time: String, message: String) = "${grey(time)} ${cyan("[vite]")} $message"

    val project = ProjectEntry(id = "p-web", name = PROJECT, isCurrent = true, chatCount = 3)

    private val viteBanner = listOf(
        "${grey("$")} bun run dev",
        "${grey("$")} vite --host",
        "",
        "  ${ESC}1;32mVITE$RESET ${green("v6.0.3")}  ${grey("ready in")} 412 ms",
        "",
        "  ${green("➜")}  ${bold("Local")}:   ${cyan("http://localhost:5173/")}",
        "  ${green("➜")}  ${bold("Network")}: ${cyan("http://192.168.1.20:5173/")}",
        "  ${grey("➜  press h + enter to show help")}",
    )

    private val viteWarning = vite("9:38:51", yellow("warning: \"useSession\" is not exported by \"src/lib/session.ts\""))

    private val viteLog = viteBanner + listOf(
        vite("9:29:14", "hmr update /src/routes/login.tsx"),
        vite("9:31:02", "hmr update /src/lib/session.ts"),
        vite("9:33:40", "page reload src/main.tsx"),
        viteWarning,
        vite("9:39:07", "hmr update /src/lib/session.ts ${grey("(x2)")}"),
        vite("9:40:57", "hmr update /src/routes/login.tsx"),
    )

    private val laterMessages = listOf(
        "hmr update /src/lib/session.ts",
        "hmr update /src/routes/login.tsx",
        "page reload src/main.tsx",
    )

    private val viteLater = listOf(
        "9:41:20", "9:41:34", "9:41:52", "9:42:10", "9:42:31", "9:42:58", "9:43:12", "9:43:40", "9:44:05", "9:44:31",
        "9:45:02", "9:45:18", "9:45:47", "9:46:09", "9:46:33", "9:47:01", "9:47:26", "9:47:58", "9:48:15", "9:48:40",
    ).mapIndexed { i, time -> vite(time, laterMessages[i % laterMessages.size]) }

    private val migrateLog = listOf(
        "${grey("$")} bun run db:migrate",
        "${grey("$")} drizzle-kit migrate",
        "Reading config file 'drizzle.config.ts'",
        "Using 'pg' driver for database querying",
        "${green("[✓]")} applied 0007_sessions",
        "${grey("[ ]")} applying 0008_uploads…",
        red("error: relation \"uploads\" already exists"),
        grey("    at Parser.parseErrorMessage (pg-protocol/dist/parser.js:283:98)"),
        grey("    at Parser.handlePacket (pg-protocol/dist/parser.js:122:29)"),
        "  code: ${green("'42P07'")},",
        "  severity: ${green("'ERROR'")}",
        red("error: script \"db:migrate\" exited with code 1"),
    )

    private class Screen(val lines: List<ScreenLine>, val cursor: Cursor)

    private fun Line.toScreenLine() = ScreenLine(cells.toList(), wrapped)

    /** Feeds [output] (one string per line) through a [cols] x [rows] emulator and reads its screen. */
    private fun screen(output: List<String>, rows: Int, cols: Int = COLS): Screen {
        val term = Term(cols, rows)
        term.advance(output.joinToString("\r\n").encodeToByteArray())
        val lines = (0 until term.rows).map { row -> term.screenLine(row)?.toScreenLine() ?: ScreenLine(emptyList(), false) }
        return Screen(lines, term.cursor)
    }

    /** The mockup's list. */
    fun rows(): List<TerminalRowUi> = listOf(
        TerminalRowUi("t-dev", "bun run dev", null, TerminalStatusUi.Live, "Listening on http://localhost:3000", "now"),
        TerminalRowUi("t-claude", "claude", null, TerminalStatusUi.Live, "Waiting for input", "4m"),
        TerminalRowUi("t-log", "git log", null, TerminalStatusUi.Exited(code = 0, signal = null), "8f58b0c Fix the upload limit", "1h"),
        TerminalRowUi("t-bash", "bash", null, TerminalStatusUi.Live, "octo@studio troupe-web $", "3h"),
    )

    fun list(): TerminalListUiState = TerminalListUiState(
        project = project,
        computerName = COMPUTER,
        phase = TerminalListPhase.Ready,
        rows = rows(),
        saved = listOf(
            SavedScreenUi("s-merge", "Test run before the merge", "Yesterday"),
            SavedScreenUi("s-memory", "Memory check", "Tue"),
        ),
        savedCount = 3,
    )

    fun listEmpty(): TerminalListUiState = list().copy(rows = emptyList(), saved = emptyList(), savedCount = 0)

    /** The computer went away with the list on the phone. */
    fun listAway(): TerminalListUiState = list().copy(
        rows = rows().map { if (it.status == TerminalStatusUi.Live) it.copy(status = TerminalStatusUi.Connecting) else it },
        away = "This is what the phone read before $COMPUTER went offline.",
    )

    fun listUnavailable(): TerminalListUiState = list().copy(
        rows = emptyList(),
        saved = emptyList(),
        savedCount = 0,
        phase = TerminalListPhase.Unavailable("Terminals show here once $COMPUTER is connected."),
    )

    fun listNoProject(): TerminalListUiState = listUnavailable().copy(project = null, phase = TerminalListPhase.NoProject)

    /** What a row can say besides the mockup's: every way to end, one that is elsewhere, and words that never stop. */
    fun listStates(): TerminalListUiState = list().copy(
        rows = listOf(
            TerminalRowUi("s-1", "Terminal 1", null, TerminalStatusUi.Live),
            TerminalRowUi("s-2", "migrate", "database", TerminalStatusUi.Exited(1, null), "error: relation \"uploads\" already exists", "9:38 AM"),
            TerminalRowUi("s-3", "tests", null, TerminalStatusUi.Exited(0, null), "Ran 214 tests across 31 files. [3.12s]", "9:12 AM"),
            TerminalRowUi("s-4", "Terminal 4", PROJECT, TerminalStatusUi.NotOpen(elsewhere = true)),
            TerminalRowUi("s-5", "Terminal 5", PROJECT, TerminalStatusUi.NotOpen(elsewhere = false)),
            TerminalRowUi("s-6", "watcher", null, TerminalStatusUi.Ended("claim revoked"), "watching 1,204 files", "Yesterday"),
            TerminalRowUi(
                "s-7",
                "bun run build --filter=./packages/a-very-long-package-name --watch",
                "a-very-long-package-name-in-a-folder",
                TerminalStatusUi.Live,
                "transforming (1204) node_modules/some-package/dist/chunks/index.production.min.js",
                "now",
            ),
        ),
        saved = emptyList(),
        savedCount = 0,
    )

    /** `e-new`: the shell picked, three commands typed here before. */
    fun newTerminal(): TerminalListUiState = list().copy(
        newTerminal = NewTerminalUi(
            run = null,
            recent = listOf("bun test login", "bun run db:migrate", "bun run dev"),
            folder = "~/code/$PROJECT",
            computerName = COMPUTER,
        ),
    )

    /** `e-session`: dev server running vite, following the live screen. */
    fun session(): TerminalSessionUiState {
        val screen = screen(viteLog + "", rows = 34)
        return TerminalSessionUiState(
            id = "t-dev",
            name = "dev server",
            detail = "bun run dev · $PROJECT",
            status = TerminalStatusUi.Live,
            cols = COLS,
            rows = 34,
            lines = screen.lines,
            cursor = screen.cursor,
            scrollbackLines = 384,
            totalLines = 418,
        )
    }

    /** `e-session-read`: keyboard down, scrolled back into the log while 14 new lines came in. */
    fun sessionReading(): TerminalSessionUiState {
        val all = screen(
            viteLog.take(8) + listOf(
                vite("9:29:14", "hmr update /src/routes/login.tsx"),
                vite("9:31:02", "hmr update /src/lib/session.ts"),
                vite("9:33:40", "page reload src/main.tsx"),
                vite("9:36:18", "hmr update /src/routes/login.tsx"),
                viteWarning,
                "  src/routes/login.tsx:4:9",
                "  4 | import { useSession } from \"../lib/session\"",
                vite("9:39:07", "hmr update /src/lib/session.ts ${grey("(x2)")}"),
                vite("9:40:57", "hmr update /src/routes/login.tsx"),
            ) + viteLater,
            rows = 60,
        )
        return session().copy(
            lines = all.lines.drop(5).take(40),
            cursor = null,
            scrolledBack = 22,
            newLines = 14,
        )
    }

    /** `e-session-read` with the warning held: from "warning:" to the end of its wrapped half. */
    internal fun readingSelection(): TerminalSelection {
        val lines = sessionReading().lines
        val row = lines.indexOfFirst { it.text.contains("warning:") }.coerceAtLeast(0)
        val col = lines[row].text.indexOf("warning:").coerceAtLeast(0)
        val end = (row + 1).coerceAtMost(lines.lastIndex)
        return TerminalSelection(CellPos(row, col), CellPos(end, (lines[end].text.length - 1).coerceAtLeast(0)))
    }

    fun sessionViewOnly(): TerminalSessionUiState = session().copy(readOnly = true)

    /** `e-actions`: the actions sheet over the running dev server. */
    fun actions(): TerminalSessionUiState = session().copy(sheet = SessionSheet.Actions)

    /** `e-exited`: migrate failed with code 1. */
    fun exited(): TerminalSessionUiState {
        val screen = screen(migrateLog, rows = 30)
        return TerminalSessionUiState(
            id = "t-migrate",
            name = "migrate",
            detail = "bun run db:migrate · $PROJECT",
            status = TerminalStatusUi.Exited(code = 1, signal = null),
            cols = COLS,
            rows = 30,
            lines = screen.lines,
            cursor = null,
            totalLines = 12,
            exited = ExitedUi(
                code = 1,
                signal = null,
                whenLabel = "9:38, 3m ago",
                lastError = "relation \"uploads\" already exists",
            ),
        )
    }

    /** Three saved here, the first open over three open terminals. */
    fun snapshots(): SnapshotsUiState = SnapshotsUiState(
        projectName = PROJECT,
        snapshots = listOf(
            SnapshotUi("s-migration", "Before the migration", "Today 9:12", listOf("dev server", "tests", "migrate")),
            SnapshotUi("s-smoke", "Release smoke test", "Yesterday 18:40", listOf("dev server", "tests")),
            SnapshotUi("s-clean", "Clean dev setup", "12 Dec", listOf("dev server")),
        ),
        expandedId = "s-migration",
        openTerminals = 3,
        runningNames = listOf("dev server"),
        saveFirst = true,
    )

    fun snapshotsAway(): SnapshotsUiState = snapshots().copy(away = "This is what the phone read before $COMPUTER went offline.")

    fun snapshotsEmpty(): SnapshotsUiState = SnapshotsUiState(projectName = PROJECT)
}
