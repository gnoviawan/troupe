package dev.usetroupe.android.ui

import dev.usetroupe.android.core.design.clockTime
import dev.usetroupe.android.core.model.TerminalSetEntry
import dev.usetroupe.android.core.terminal.ScreenLine
import dev.usetroupe.android.core.terminal.TerminalKey
import dev.usetroupe.android.core.terminal.TerminalLinkState
import dev.usetroupe.android.core.terminal.TerminalScreen
import dev.usetroupe.android.core.terminal.TerminalStatus
import dev.usetroupe.android.feature.projects.shell.rowTime
import dev.usetroupe.android.feature.projects.terminal.ExitedUi
import dev.usetroupe.android.feature.projects.terminal.HistoryCommandUi
import dev.usetroupe.android.feature.projects.terminal.SavedScreenUi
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

/** What a row says of a screen. A busy program changes the screen many times a second, a row far less. */
data class TerminalGlance(val status: TerminalStatus, val cwd: String?, val lastLine: String?, val lastOutputAtMs: Long?)

/** What the list knows about one terminal: the host's entry, and a glance at the screen when it is open here. */
data class TerminalFacts(val id: String, val entry: TerminalSetEntry?, val glance: TerminalGlance?)

/** The Terminal tab's pure mapping from the host's set, the open sessions and this phone's notes. */
object TerminalMapping {
    /** The host's order (ids sort by spawn time, `set_watch.rs:72`), then terminals only this phone still holds. */
    fun facts(set: List<TerminalSetEntry>, glances: Map<String, TerminalGlance>): List<TerminalFacts> {
        val listed = set.map { TerminalFacts(it.terminalId, it, glances[it.terminalId]) }
        val ids = set.mapTo(HashSet()) { it.terminalId }
        val held = glances.filterKeys { it !in ids }.map { (id, glance) -> TerminalFacts(id, null, glance) }
        return listed + held
    }

    fun glance(screen: TerminalScreen): TerminalGlance = TerminalGlance(
        status = screen.status,
        cwd = screen.cwd,
        lastLine = screen.lines.asReversed().firstNotNullOfOrNull { line -> oneLine(line.text).ifBlank { null } },
        lastOutputAtMs = screen.lastOutputAtMs,
    )

    /** A refused claim says nothing about the shell. While the host lists the terminal it may still run. */
    fun status(status: TerminalStatus?, entry: TerminalSetEntry?): TerminalStatusUi = when (status) {
        null -> TerminalStatusUi.NotOpen(elsewhere = entry?.attached == true)
        TerminalStatus.Connecting -> TerminalStatusUi.Connecting
        TerminalStatus.Live -> TerminalStatusUi.Live
        is TerminalStatus.Exited -> TerminalStatusUi.Exited(status.exitCode, status.signal)
        is TerminalStatus.Lost -> if (entry == null) TerminalStatusUi.Ended(status.message) else TerminalStatusUi.NotOpen(entry.attached)
    }

    /** "Terminal <n>" by position for a terminal this phone never named. */
    fun name(id: String, index: Int, names: Map<String, String>): String =
        names[id]?.let(::oneLine)?.ifBlank { null } ?: "Terminal ${index + 1}"

    /** [projectPath] is the folder every terminal starts in: a row names its folder only when it is another one, or has nothing else to say. */
    fun rows(
        facts: List<TerminalFacts>,
        names: Map<String, String>,
        projectPath: String?,
        now: Long,
        zone: ZoneId,
        locale: Locale,
        closing: Set<String> = emptySet(),
    ): List<TerminalRowUi> = facts.mapIndexed { index, f ->
        val cwd = f.glance?.cwd ?: f.entry?.cwd
        val lastLine = f.glance?.lastLine
        TerminalRowUi(
            id = f.id,
            name = name(f.id, index, names),
            folder = cwd?.takeIf { lastLine == null || it.trimEnd('/') != projectPath?.trimEnd('/') }?.let(::baseName),
            status = if (f.id in closing) TerminalStatusUi.Closing else status(f.glance?.status, f.entry),
            lastLine = lastLine,
            time = f.glance?.lastOutputAtMs?.let { rowTime(it, now, zone, locale) },
        )
    }

    fun phase(
        hasProject: Boolean,
        hubReady: Boolean,
        link: TerminalLinkState?,
        set: List<TerminalSetEntry>?,
        computer: String,
        away: Boolean = false,
    ): TerminalListPhase = when {
        away && hasProject && set != null -> TerminalListPhase.Ready
        away -> TerminalListPhase.Unavailable(AwayWords.instead("Terminals", computer))
        !hasProject -> TerminalListPhase.NoProject
        !hubReady -> TerminalListPhase.Unavailable(AwayWords.instead("Terminals", computer))
        link is TerminalLinkState.Unavailable -> TerminalListPhase.Unavailable("This phone cannot reach the terminals on $computer.")
        set == null -> TerminalListPhase.Loading
        else -> TerminalListPhase.Ready
    }

    /** The second line of the session header: "zsh · troupe-web". */
    fun detail(screen: TerminalScreen?, entry: TerminalSetEntry?): String =
        listOfNotNull(screen?.shell?.let(::baseName), (screen?.cwd ?: entry?.cwd)?.let(::baseName)).joinToString(" · ")

    fun exited(screen: TerminalScreen, exitedAtMs: Long?, now: Long, zone: ZoneId, locale: Locale): ExitedUi? {
        val s = screen.status as? TerminalStatus.Exited ?: return null
        val lastError = if (s.exitCode != null && s.exitCode != 0) {
            screen.lines.lastOrNull { ERROR.containsMatchIn(it.text) }?.let { oneLine(it.text) }?.removePrefix("error: ")
        } else {
            null
        }
        return ExitedUi(s.exitCode, s.signal, exitedAtMs?.let { exitedWhen(it, now, zone, locale) }, lastError)
    }

    /** "09:38, 3m ago". */
    fun exitedWhen(at: Long, now: Long, zone: ZoneId, locale: Locale): String =
        "${clockTime(Instant.ofEpochMilli(at).atZone(zone), locale)}, ${ago(at, now)}"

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

    /** "Today 09:12", "Yesterday 18:40", "12 Dec". */
    fun snapshotWhen(at: Long, now: Long, zone: ZoneId, locale: Locale): String {
        val time = Instant.ofEpochMilli(at).atZone(zone)
        val today = Instant.ofEpochMilli(now).atZone(zone).toLocalDate()
        val clock = clockTime(time, locale)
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
        list.map { s -> SnapshotUi(s.id, oneLine(s.name), snapshotWhen(s.createdAtMs, now, zone, locale), s.terminals.map { oneLine(it.name) }) }

    /** The name of saved screens nobody named: "28 Dec, 09:12". It is read on other days, so it holds the date. */
    fun savedName(now: Long, zone: ZoneId, locale: Locale): String {
        val time = Instant.ofEpochMilli(now).atZone(zone)
        return "${DateTimeFormatter.ofPattern("d MMM", locale).format(time)}, ${clockTime(time, locale)}"
    }

    /** The newest saved screens, as the list shows them under the terminals. */
    fun saved(list: List<Snapshot>, now: Long, zone: ZoneId, locale: Locale): List<SavedScreenUi> =
        list.take(SAVED_SHOWN).map { SavedScreenUi(it.id, oneLine(it.name), rowTime(it.createdAtMs, now, zone, locale)) }

    /** [lines] of output as the first message of a chat. The fence is longer than any in the output, so none of it gets out. */
    fun chatDraft(lines: List<String>): String {
        val text = lines.joinToString("\n")
        val longest = TICKS.findAll(text).maxOfOrNull { it.value.length } ?: 0
        val fence = "`".repeat(maxOf(3, longest + 1))
        return "$fence\n$text\n$fence\n"
    }

    /** Every line's text with trailing blank lines dropped: Copy all output and snapshots. */
    fun text(lines: List<ScreenLine>): List<String> = lines.map { it.text }.dropLastWhile { it.isBlank() }

    /**
     * The rows to draw when scrolled [back] lines into the scrollback: the end of the loaded
     * [history] window, then the top of the screen. [back] is already clamped.
     */
    fun window(history: List<ScreenLine>, screen: TerminalScreen, back: Int): List<ScreenLine> =
        if (back <= 0) screen.lines else (history + screen.lines).take(screen.rows)

    private fun baseName(path: String): String = path.trimEnd('/', '\\').substringAfterLast('/').substringAfterLast('\\').ifEmpty { path }.let(::oneLine)

    private const val SAVED_SHOWN = 2
    private val TICKS = Regex("`+")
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
