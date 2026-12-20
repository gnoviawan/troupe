package dev.usetroupe.android.ui

import dev.usetroupe.android.core.model.TerminalSetEntry
import dev.usetroupe.android.core.terminal.ScreenLine
import dev.usetroupe.android.core.terminal.TerminalKey
import dev.usetroupe.android.core.terminal.TerminalLinkState
import dev.usetroupe.android.core.terminal.TerminalScreen
import dev.usetroupe.android.core.terminal.TerminalStatus
import dev.usetroupe.android.feature.projects.terminal.ExitedUi
import dev.usetroupe.android.feature.projects.terminal.HistoryCommandUi
import dev.usetroupe.android.feature.projects.terminal.SnapshotUi
import dev.usetroupe.android.feature.projects.terminal.TerminalListPhase
import dev.usetroupe.android.feature.projects.terminal.TerminalRowUi
import dev.usetroupe.android.feature.projects.terminal.TerminalStatusUi
import dev.usetroupe.android.terminal.HistoryEntry
import dev.usetroupe.android.terminal.Snapshot
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

/** What the list knows about one terminal: the host's entry, and the screen when it is open here. */
data class TerminalFacts(val id: String, val entry: TerminalSetEntry?, val screen: TerminalScreen?)

/** The Terminal tab's pure mapping from the host's set, the open sessions and this phone's notes. */
object TerminalMapping {
    /** The host's order (ids sort by spawn time, `set_watch.rs:72`), then terminals only this phone still holds. */
    fun facts(set: List<TerminalSetEntry>, screens: Map<String, TerminalScreen>): List<TerminalFacts> {
        val listed = set.map { TerminalFacts(it.terminalId, it, screens[it.terminalId]) }
        val ids = set.mapTo(HashSet()) { it.terminalId }
        val held = screens.filterKeys { it !in ids }.map { (id, screen) -> TerminalFacts(id, null, screen) }
        return listed + held
    }

    fun status(screen: TerminalScreen?, entry: TerminalSetEntry?): TerminalStatusUi {
        if (screen == null) return TerminalStatusUi.NotOpen(elsewhere = entry?.attached == true)
        return when (val s = screen.status) {
            TerminalStatus.Connecting -> TerminalStatusUi.Connecting
            TerminalStatus.Live -> TerminalStatusUi.Live
            is TerminalStatus.Exited -> TerminalStatusUi.Exited(s.exitCode, s.signal)
            is TerminalStatus.Lost -> TerminalStatusUi.Ended(s.message)
        }
    }

    /** "Terminal <n>" by position for a terminal this phone never named. */
    fun name(id: String, index: Int, names: Map<String, String>): String = names[id] ?: "Terminal ${index + 1}"

    fun rows(facts: List<TerminalFacts>, names: Map<String, String>): List<TerminalRowUi> =
        facts.mapIndexed { index, f ->
            TerminalRowUi(
                id = f.id,
                name = name(f.id, index, names),
                shell = f.screen?.shell?.let(::baseName),
                folder = (f.screen?.cwd ?: f.entry?.cwd)?.let(::baseName),
                status = status(f.screen, f.entry),
                preview = f.screen?.let(::lastLine),
            )
        }

    fun phase(
        hasProject: Boolean,
        hubReady: Boolean,
        link: TerminalLinkState?,
        set: List<TerminalSetEntry>?,
        computer: String,
    ): TerminalListPhase = when {
        !hasProject -> TerminalListPhase.NoProject
        !hubReady -> TerminalListPhase.Unavailable("Terminals show here once $computer is connected.")
        link is TerminalLinkState.Unavailable -> TerminalListPhase.Unavailable("This phone cannot reach the terminals on $computer.")
        set == null -> TerminalListPhase.Loading
        else -> TerminalListPhase.Ready
    }

    /** The second line of the session header: "zsh · troupe-web". */
    fun detail(screen: TerminalScreen?, entry: TerminalSetEntry?): String =
        listOfNotNull(screen?.shell?.let(::baseName), (screen?.cwd ?: entry?.cwd)?.let(::baseName)).joinToString(" · ")

    fun lastLine(screen: TerminalScreen): ScreenLine? = screen.lines.lastOrNull { it.text.isNotBlank() }

    fun exited(screen: TerminalScreen, exitedAtMs: Long?, now: Long, zone: ZoneId, locale: Locale): ExitedUi? {
        val s = screen.status as? TerminalStatus.Exited ?: return null
        val lastError = if (s.exitCode != null && s.exitCode != 0) {
            screen.lines.lastOrNull { ERROR.containsMatchIn(it.text) }?.text?.trim()?.removePrefix("error: ")
        } else {
            null
        }
        return ExitedUi(s.exitCode, s.signal, exitedAtMs?.let { exitedWhen(it, now, zone, locale) }, lastError)
    }

    /** "9:38, 3m ago". */
    fun exitedWhen(at: Long, now: Long, zone: ZoneId, locale: Locale): String {
        val clock = DateTimeFormatter.ofPattern("H:mm", locale).format(Instant.ofEpochMilli(at).atZone(zone))
        return "$clock, ${ago(at, now)}"
    }

    /** "Just now", "<n>m ago", "<n>h ago", "<n>d ago" (the web's command history words). */
    fun ago(at: Long, now: Long): String {
        val minutes = (now - at).coerceAtLeast(0) / 60_000L
        return when {
            minutes < 1 -> "Just now"
            minutes < 60 -> "${minutes}m ago"
            minutes < 24 * 60 -> "${minutes / 60}h ago"
            else -> "${minutes / (24 * 60)}d ago"
        }
    }

    /** "Today 9:12", "Yesterday 18:40", "12 Dec". */
    fun snapshotWhen(at: Long, now: Long, zone: ZoneId, locale: Locale): String {
        val time = Instant.ofEpochMilli(at).atZone(zone)
        val today = Instant.ofEpochMilli(now).atZone(zone).toLocalDate()
        val clock = DateTimeFormatter.ofPattern("H:mm", locale).format(time)
        return when (time.toLocalDate()) {
            today -> "Today $clock"
            today.minusDays(1) -> "Yesterday $clock"
            else -> DateTimeFormatter.ofPattern("d MMM", locale).format(time)
        }
    }

    fun history(entries: List<HistoryEntry>, now: Long): List<HistoryCommandUi> =
        entries.map { HistoryCommandUi(it.command, it.terminalName, ago(it.atMs, now)) }

    /** New terminal's Recent chips: distinct commands, newest first. */
    fun recent(entries: List<HistoryEntry>, limit: Int = 4): List<String> = entries.map { it.command }.distinct().take(limit)

    fun snapshots(list: List<Snapshot>, now: Long, zone: ZoneId, locale: Locale): List<SnapshotUi> =
        list.map { s -> SnapshotUi(s.id, s.name, snapshotWhen(s.createdAtMs, now, zone, locale), s.terminals.map { it.name }) }

    /** Every line's text with trailing blank lines dropped: Copy all output and snapshots. */
    fun text(lines: List<ScreenLine>): List<String> = lines.map { it.text }.dropLastWhile { it.isBlank() }

    /**
     * The rows to draw when scrolled [back] lines into the scrollback: the end of the loaded
     * [history] window, then the top of the screen. [back] is already clamped.
     */
    fun window(history: List<ScreenLine>, screen: TerminalScreen, back: Int): List<ScreenLine> =
        if (back <= 0) screen.lines else (history + screen.lines).take(screen.rows)

    private fun baseName(path: String): String = path.trimEnd('/', '\\').substringAfterLast('/').substringAfterLast('\\').ifEmpty { path }

    private val ERROR = Regex("error", RegexOption.IGNORE_CASE)
}

/**
 * Follows what is typed on this phone to learn the commands it runs, for Command history. Only a
 * line typed plainly counts: arrows, Tab and other edits make the line unknowable (the shell may
 * have completed or recalled something), so it is dropped. Ctrl+C or Ctrl+U start a clean line.
 */
class LineTracker {
    private val line = StringBuilder()
    private var known = true

    /** Returns the commands [text] ran (it may hold line breaks). */
    fun input(text: String): List<String> {
        val ran = ArrayList<String>()
        for (ch in text) {
            when (ch) {
                '\r', '\n' -> commit()?.let(ran::add)
                '\u007f', '\b' -> if (line.isNotEmpty()) line.setLength(line.length - 1)
                else -> if (ch < ' ') known = false else line.append(ch)
            }
        }
        return ran
    }

    fun key(key: TerminalKey): String? = when (key) {
        TerminalKey.Enter -> commit()
        TerminalKey.Backspace -> {
            if (line.isNotEmpty()) line.setLength(line.length - 1)
            null
        }
        else -> {
            known = false
            null
        }
    }

    fun control(char: Char) {
        when (char.uppercaseChar()) {
            'C', 'U' -> reset()
            else -> known = false
        }
    }

    /** A command picked from history now sits at the prompt, unsent. */
    fun typed(command: String) {
        line.append(command)
    }

    private fun commit(): String? {
        val command = line.toString().trim().takeIf { known && it.isNotEmpty() }
        reset()
        return command
    }

    private fun reset() {
        line.setLength(0)
        known = true
    }
}
