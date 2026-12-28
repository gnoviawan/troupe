package dev.usetroupe.android.feature.projects.terminal

import dev.usetroupe.android.core.design.ToastMessage
import dev.usetroupe.android.core.terminal.ScreenLine
import dev.usetroupe.android.core.terminal.TerminalKey
import dev.usetroupe.android.core.terminal.vt.Cursor
import dev.usetroupe.android.feature.projects.shell.ProjectEntry

/**
 * The Terminal tab's screens as plain data (mockup `e-*`). The app maps `:core:terminal`
 * sessions and the host's `terminals` watch onto these; the screens never touch the network.
 */

/** Where one terminal stands, as a list row and the session header say it. */
sealed interface TerminalStatusUi {
    /** Attaching, or re-attaching after the socket dropped: a muted spinner. */
    data object Connecting : TerminalStatusUi

    /** Asked to close, and the computer has not said yet that the shell ended: a muted spinner. */
    data object Closing : TerminalStatusUi

    /** Attached on this phone and the PTY runs: "Live" with the live dot. */
    data object Live : TerminalStatusUi

    /**
     * Listed by the host but not open on this phone, so its state is unknown here. [elsewhere]:
     * another device holds it ("Open on another device"), else "Not open on this phone".
     */
    data class NotOpen(val elsewhere: Boolean) : TerminalStatusUi

    /** The PTY ended: "Exited · code n" (destructive when the code is not 0), or "Exited". */
    data class Exited(val code: Int?, val signal: Int?) : TerminalStatusUi

    /** The host refused the attach and does not list the terminal any more: "Ended". */
    data class Ended(val message: String) : TerminalStatusUi
}

/** One row of the list. Its words are safe to show as they are: one line, no control or direction characters. */
data class TerminalRowUi(
    val id: String,
    /** The name this phone gave it, else "Terminal <n>". */
    val name: String,
    /** The folder's last part, when it is not the project's own or nothing else is known. */
    val folder: String?,
    val status: TerminalStatusUi,
    /** The last line of output; null when the terminal is not open on this phone. */
    val lastLine: String? = null,
    /** When the last output came in ("now", "4m"); null while this phone has seen none. */
    val time: String? = null,
)

/** A saved screen as the list shows it under the terminals. */
data class SavedScreenUi(val id: String, val name: String, val time: String)

/** Why the list cannot show terminals. */
sealed interface TerminalListPhase {
    data object Loading : TerminalListPhase

    /** No project picked on this computer. */
    data object NoProject : TerminalListPhase

    /** The computer is not connected, or the terminal socket cannot be reached. [message] says why. */
    data class Unavailable(val message: String) : TerminalListPhase

    data object Ready : TerminalListPhase
}

/** The New terminal sheet (`e-new`). It always uses the project's default shell. */
data class NewTerminalUi(
    /** "Shell" (null) or one of [recent]. */
    val run: String? = null,
    /** Commands typed on this phone in this project, newest first (at most 4 shown). */
    val recent: List<String> = emptyList(),
    val name: String = "",
    /** The folder it opens in, e.g. the project path; shown in the footer. */
    val folder: String? = null,
    val computerName: String? = null,
    /** Spawning: the button shows a spinner and does nothing. */
    val opening: Boolean = false,
    val error: String? = null,
    /** The computer went away under the sheet: Open is off and this says why. */
    val blocked: String? = null,
)

/** The Terminal tab: the project's terminals and the screens saved of them. */
data class TerminalListUiState(
    val project: ProjectEntry? = null,
    val computerName: String? = null,
    val phase: TerminalListPhase = TerminalListPhase.Loading,
    val rows: List<TerminalRowUi> = emptyList(),
    /** The newest saved screens. */
    val saved: List<SavedScreenUi> = emptyList(),
    val savedCount: Int = 0,
    /** The computer is not there: [rows] are what the phone read last, and this sentence says so. */
    val away: String? = null,
    /** A view-only device cannot start terminals or bring saved ones back. */
    val readOnly: Boolean = false,
    val newTerminal: NewTerminalUi? = null,
    val toast: ToastMessage? = null,
)

sealed interface TerminalListEvent {
    data object OpenProjects : TerminalListEvent

    data class Open(val terminalId: String) : TerminalListEvent

    /** All saved screens, with [id] open. */
    data class OpenSaved(val id: String) : TerminalListEvent

    /** The saved screens with the sheet that saves the terminals open now. */
    data object SaveScreens : TerminalListEvent

    data object NewTerminal : TerminalListEvent

    data class NewRun(val command: String?) : TerminalListEvent

    data class NewName(val name: String) : TerminalListEvent

    data object NewOpen : TerminalListEvent

    data object NewDismiss : TerminalListEvent

    data object ToastShown : TerminalListEvent
}

/** A sheet over the session screen. One at a time. */
sealed interface SessionSheet {
    /** `e-actions`. */
    data object Actions : SessionSheet

    data class Rename(val draft: String) : SessionSheet

    /** Commands typed on this phone in this project, newest first. */
    data class History(val commands: List<HistoryCommandUi>) : SessionSheet

    /** Close terminal asks first when the PTY still runs. */
    data object ConfirmClose : SessionSheet
}

data class HistoryCommandUi(val command: String, val terminalName: String, val whenLabel: String)

/** `e-exited`: the panel under a terminal whose PTY ended. */
data class ExitedUi(
    val code: Int?,
    val signal: Int?,
    /** "9:38, 3m ago"; null when the phone did not see it end. */
    val whenLabel: String?,
    /** The last screen row that reads like an error, shown in the code box; null for none. */
    val lastError: String?,
)

/** `e-session` / `e-session-read`: one terminal full screen. */
data class TerminalSessionUiState(
    val id: String,
    val name: String,
    /** "zsh · troupe-web": the header's second line. */
    val detail: String,
    val status: TerminalStatusUi,
    val cols: Int,
    val rows: Int,
    /** The rows to draw, top to bottom: the screen, or a window into the scrollback. */
    val lines: List<ScreenLine>,
    /** The cursor while following the live screen; null when scrolled back or hidden. */
    val cursor: Cursor?,
    /** How many lines the view is scrolled back from the live screen; 0 follows output. */
    val scrolledBack: Int = 0,
    /** Lines that arrived while scrolled back: "Jump to latest · n new lines". */
    val newLines: Int = 0,
    /** Lines kept above the screen, so the view knows how far it can scroll. */
    val scrollbackLines: Int = 0,
    /** This device is view-only on the computer: no keyboard, no keys, no paste. */
    val readOnly: Boolean = false,
    /** Terminal text size in sp (the `e-session-read` stepper). */
    val fontSize: Int = DEFAULT_FONT_SIZE,
    /** Every line in the terminal, for Copy all output: its count is shown in the sheet. */
    val totalLines: Int = 0,
    val exited: ExitedUi? = null,
    val sheet: SessionSheet? = null,
    val toast: ToastMessage? = null,
) {
    companion object {
        const val DEFAULT_FONT_SIZE: Int = 13
        const val MIN_FONT_SIZE: Int = 9
        const val MAX_FONT_SIZE: Int = 22
    }
}

sealed interface TerminalSessionEvent {
    data object Back : TerminalSessionEvent

    /** Typed text (IME commit or a hardware key's character). */
    data class Input(val text: String) : TerminalSessionEvent

    data class Key(val key: TerminalKey) : TerminalSessionEvent

    /** Ctrl plus [char]: the C0 control it names. */
    data class Control(val char: Char) : TerminalSessionEvent

    data class Paste(val text: String) : TerminalSessionEvent

    /** The drawing area holds [cols] x [rows] cells after a layout or IME change. */
    data class Resize(val cols: Int, val rows: Int) : TerminalSessionEvent

    /** Scroll by [lines]: positive goes back into the scrollback, negative towards the live screen. */
    data class Scroll(val lines: Int) : TerminalSessionEvent

    data object JumpToLatest : TerminalSessionEvent

    data class FontSize(val delta: Int) : TerminalSessionEvent

    /** Copy [text] (the selection) to the clipboard. */
    data class Copy(val text: String) : TerminalSessionEvent

    data object OpenActions : TerminalSessionEvent

    data object CloseSheet : TerminalSessionEvent

    data object StartRename : TerminalSessionEvent

    data class RenameDraft(val draft: String) : TerminalSessionEvent

    data object RenameSave : TerminalSessionEvent

    /** Exited: spawn a new shell in the same folder under the same name. */
    data object Restart : TerminalSessionEvent

    data object Clear : TerminalSessionEvent

    data object CopyAll : TerminalSessionEvent

    /** Opens Home's composer with the output as the draft. */
    data object SendToChat : TerminalSessionEvent

    data object ShowHistory : TerminalSessionEvent

    /** Types [command] at the prompt without running it. */
    data class InsertHistory(val command: String) : TerminalSessionEvent

    /** Ctrl+C: stops the foreground process; the terminal stays. */
    data object StopProcess : TerminalSessionEvent

    /** Kills the PTY (after the confirm when it still runs) and leaves the screen. */
    data object CloseTerminal : TerminalSessionEvent

    data object ConfirmClose : TerminalSessionEvent

    data object ToastShown : TerminalSessionEvent
}

/** One saved snapshot (`e-snapshots`). */
data class SnapshotUi(
    val id: String,
    val name: String,
    /** "Today 9:12", "Yesterday 18:40", "12 Dec". */
    val whenLabel: String,
    val terminalNames: List<String>,
)

/** The screens this phone saved for the project. */
data class SnapshotsUiState(
    val projectName: String? = null,
    val snapshots: List<SnapshotUi> = emptyList(),
    val expandedId: String? = null,
    /** The project's open terminals, which a restore replaces. */
    val openTerminals: Int = 0,
    /** Open terminals still running, named in the warning. */
    val runningNames: List<String> = emptyList(),
    val saveFirst: Boolean = true,
    /** The name field of the save sheet; null when it is not open. */
    val saveDraft: String? = null,
    val readOnly: Boolean = false,
    /** The computer is not there: nothing can be saved or restored, and this sentence says so. */
    val away: String? = null,
    /** A save or restore is running. */
    val busy: Boolean = false,
    val toast: ToastMessage? = null,
)

sealed interface SnapshotsEvent {
    data object Back : SnapshotsEvent

    data class Toggle(val id: String) : SnapshotsEvent

    data class SaveFirst(val on: Boolean) : SnapshotsEvent

    data class Restore(val id: String) : SnapshotsEvent

    data class Delete(val id: String) : SnapshotsEvent

    /** Undo on the toast of the last [Delete]. */
    data object UndoDelete : SnapshotsEvent

    data object StartSave : SnapshotsEvent

    data class SaveDraft(val name: String) : SnapshotsEvent

    data object Save : SnapshotsEvent

    data object CancelSave : SnapshotsEvent

    data object ToastShown : SnapshotsEvent
}

/**
 * TalkBack labels the E2E flows match on (`apps/android/e2e/flows/terminal.yaml`). Keep both
 * in step.
 */
object TerminalLabels {
    const val NEW_TERMINAL = "New terminal"
    const val OPEN_TERMINAL = "Open terminal"
    const val TERMINAL_OUTPUT = "Terminal output"
    const val TERMINAL_INPUT = "Terminal input"
    const val ACTIONS = "Terminal actions"
    const val CTRL = "Ctrl"
    const val RESTART = "Restart"
    const val CLOSE = "Close terminal"
    const val SAVED_SCREENS = "Saved screens"
    const val SAVE_SCREENS = "Save open terminals"
}
