package dev.usetroupe.android.feature.projects.files

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.core.design.ToastMessage

/** The Files tab's two views of one checkout. */
enum class FilesSegment { Changes, Files }

/** A file's Git state: a [letter] in the diff colours, said as a word by a screen reader. */
enum class GitWord(val label: String, val letter: String) {
    Added("Added", "A"),
    Modified("Modified", "M"),
    Deleted("Deleted", "D"),
    Renamed("Renamed", "R"),
    Untracked("New", "A"),
}

@Immutable
data class GitMark(val word: GitWord, val added: Int = 0, val removed: Int = 0)

/**
 * The Files tab root: the header, `Changes | All files`, and one of [changes] or [tree]. Nothing can
 * be written while the computer is [away] or refuses this phone ([readOnlyReason]); the page says why.
 */
@Immutable
data class FilesUiState(
    val projectName: String? = null,
    /** Null until Git answered: the tab opens on Changes when there are any. */
    val segment: FilesSegment? = null,
    val changeCount: Int = 0,
    val tree: TreeUiState = TreeUiState(),
    val changes: ChangesUiState = ChangesUiState(),
    val readOnlyReason: String? = null,
    /** The computer is not there: what was read last stays. */
    val away: Boolean = false,
    /** A one-line failure under the list ("Couldn't rename: ..."), cleared by the next action. */
    val notice: String? = null,
    val toast: ToastMessage? = null,
) {
    val canWrite: Boolean get() = readOnlyReason == null && !away
}

sealed interface LoadPhase {
    data object Loading : LoadPhase

    data object Ready : LoadPhase

    data object NoProject : LoadPhase

    /** The picked project has no folder on the computer. */
    data object NoFolder : LoadPhase

    data class Failed(val message: String) : LoadPhase
}

@Immutable
data class Crumb(val label: String, val path: String)

/** One folder at a time; [crumbs] run from the project root to this folder. */
@Immutable
data class TreeUiState(
    val phase: LoadPhase = LoadPhase.Loading,
    val crumbs: List<Crumb> = emptyList(),
    val rows: List<FileRowUi> = emptyList(),
    /** The row whose actions sheet is open. */
    val actions: FileRowUi? = null,
    /** The row being renamed in place, by path. */
    val renaming: String? = null,
    /** A new file or folder field at the top of the list. */
    val creating: NewEntry? = null,
    val confirmDelete: FileRowUi? = null,
    /** The path the actions sheet copied: its Copy path icon turns into a tick. */
    val copiedPath: String? = null,
)

enum class NewEntry { File, Folder }

@Immutable
data class FileRowUi(
    val path: String,
    val name: String,
    /** The folder relative to the project root, "" at the root. */
    val dir: String,
    val isDirectory: Boolean,
    /** "312 B · Fri"; empty for folders. */
    val meta: String = "",
    val git: GitMark? = null,
    val ignored: Boolean = false,
)

/** What of a changed file goes into the commit. */
enum class Tick {
    Out,

    /** The part that is staged on the computer, and not the rest. */
    Part,
    In,
}

@Immutable
data class ChangesUiState(
    val phase: LoadPhase = LoadPhase.Loading,
    /** The current branch, null on a detached HEAD. */
    val branch: String? = null,
    /** What the header says after the computer: "main", "main, 1 ahead". Null before Git answered. */
    val branchLine: String? = null,
    val rows: List<ChangeRowUi> = emptyList(),
    /** The first line is the commit's title, the rest its description. */
    val message: String = "",
    /** Changes when the page itself sets [message]: after a commit, and for another project. */
    val messageId: Int = 0,
    /** The one button. Null when there is nothing to commit and nothing to push. */
    val action: GitAction? = null,
    val busy: GitBusy? = null,
    val trouble: GitTrouble? = null,
    val branchSheet: BranchSheetUi? = null,
) {
    val ticked: Int get() = rows.count { it.tick != Tick.Out }

    /** "All" while a file could still be ticked, "None" while one could be left out, null for neither. */
    val tickAll: Tick?
        get() = when {
            rows.any { it.canLeaveOut && it.tick == Tick.Out } -> Tick.In
            rows.any { it.canLeaveOut } -> Tick.Out
            else -> null
        }
}

enum class GitBusy { Committing, Pushing, Switching }

sealed interface GitAction {
    val enabled: Boolean

    data class Commit(override val enabled: Boolean) : GitAction

    /** [label] fits beside the message, [full] is the button on its own. */
    data class Push(val label: String, val full: String, override val enabled: Boolean) : GitAction
}

/** Why the last commit, push or branch switch failed, and the button that helps. */
@Immutable
data class GitTrouble(val text: String, val help: GitHelp? = null)

enum class GitHelp(val label: String) { Terminal("Open Terminal") }

@Immutable
data class ChangeRowUi(
    /** Relative to the repository root, as `/git/status` reports it. */
    val path: String,
    val name: String,
    val dir: String,
    val word: GitWord,
    val added: Int = 0,
    val removed: Int = 0,
    val tick: Tick = Tick.In,
    /** False for a file whose place in the commit only the computer can change. */
    val canTick: Boolean = true,
    /** Ticked and left out are both open. A file that is staged in part is never left out from here. */
    val canLeaveOut: Boolean = canTick,
    /** "staged in part", "its own repository". */
    val note: String? = null,
)

/** The branch sheet. */
@Immutable
data class BranchSheetUi(
    val current: String?,
    val upstream: String?,
    val query: String = "",
    val local: List<String> = emptyList(),
    val remoteCount: Int = 0,
    val loading: Boolean = true,
    /** The create-branch field is open. */
    val creating: Boolean = false,
    val newName: String = "",
)

sealed interface FilesEvent {
    data class Segment(val segment: FilesSegment) : FilesEvent

    data object OpenProjects : FilesEvent

    data object Refresh : FilesEvent

    data object Search : FilesEvent

    data object History : FilesEvent

    data class GoTo(val path: String) : FilesEvent

    /** A folder row opens in place; a file row opens the viewer. */
    data class Open(val row: FileRowUi) : FilesEvent

    data class Actions(val row: FileRowUi?) : FilesEvent

    data class StartRename(val row: FileRowUi) : FilesEvent

    data class Rename(val row: FileRowUi, val name: String) : FilesEvent

    data object CancelRename : FilesEvent

    data class Duplicate(val row: FileRowUi) : FilesEvent

    data class CopyPath(val row: FileRowUi) : FilesEvent

    data class Mention(val row: FileRowUi) : FilesEvent

    data class AskDelete(val row: FileRowUi?) : FilesEvent

    data class Delete(val row: FileRowUi) : FilesEvent

    data class StartCreate(val kind: NewEntry?) : FilesEvent

    data class Create(val kind: NewEntry, val name: String) : FilesEvent

    // Changes
    data class OpenChange(val row: ChangeRowUi) : FilesEvent

    /** A tap on a file's tick box. */
    data class TickFile(val row: ChangeRowUi) : FilesEvent

    /** All or None: what [ChangesUiState.tickAll] offers. */
    data class TickAll(val tick: Tick) : FilesEvent

    data class Message(val text: String) : FilesEvent

    data class Help(val help: GitHelp) : FilesEvent

    data object ToastGone : FilesEvent

    data object Commit : FilesEvent

    data object Push : FilesEvent

    data class BranchSheet(val open: Boolean) : FilesEvent

    data class BranchQuery(val query: String) : FilesEvent

    data class SwitchBranch(val name: String) : FilesEvent

    data class StartCreateBranch(val open: Boolean) : FilesEvent

    data class NewBranchName(val name: String) : FilesEvent

    data object CreateBranch : FilesEvent
}
