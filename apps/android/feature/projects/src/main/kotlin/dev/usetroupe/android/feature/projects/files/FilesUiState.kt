package dev.usetroupe.android.feature.projects.files

import androidx.compose.runtime.Immutable

/** The Files tab's two views of one checkout (mockup `f-files`, `f-changes`). */
enum class FilesSegment { Files, Changes }

/** A file's Git state as a word in the diff colours (mockup `f-files`). */
enum class GitWord(val label: String) {
    Added("Added"),
    Modified("Modified"),
    Deleted("Deleted"),
    Renamed("Renamed"),
    Untracked("Untracked"),
}

@Immutable
data class GitMark(val word: GitWord, val added: Int = 0, val removed: Int = 0)

/**
 * The Files tab root: the project chip, the `Files | Changes` segment, and one of [tree] or
 * [changes]. [readOnly] is a computer that refuses this phone's writes: every write control is
 * disabled and [readOnlyReason] says why.
 */
@Immutable
data class FilesUiState(
    val projectName: String? = null,
    val segment: FilesSegment = FilesSegment.Files,
    /** Files with staged or unstaged changes: the count on the Changes segment. */
    val changeCount: Int = 0,
    val tree: TreeUiState = TreeUiState(),
    val changes: ChangesUiState = ChangesUiState(),
    val readOnlyReason: String? = null,
    /** A one-line outcome under the list ("Couldn't rename: ..."), cleared by the next action. */
    val notice: String? = null,
) {
    val readOnly: Boolean get() = readOnlyReason != null
}

sealed interface LoadPhase {
    data object Loading : LoadPhase

    data object Ready : LoadPhase

    /** No project is picked, or the picked one has no folder on the computer. */
    data object NoProject : LoadPhase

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
    /** The row whose actions sheet is open (mockup `f-file-actions`). */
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
    /** "312 B · 3 days ago"; empty for folders. */
    val meta: String = "",
    val git: GitMark? = null,
    val ignored: Boolean = false,
)

/** The Changes segment (mockup `f-changes`). */
@Immutable
data class ChangesUiState(
    val phase: LoadPhase = LoadPhase.Loading,
    /** The current branch, null on a detached HEAD. */
    val branch: String? = null,
    /** "2 ahead of origin", "Not published yet", "Up to date with origin". */
    val upstream: String? = null,
    val staged: List<ChangeRowUi> = emptyList(),
    val unstaged: List<ChangeRowUi> = emptyList(),
    val summary: String = "",
    val description: String = "",
    val descriptionOpen: Boolean = false,
    val commit: CommitButton = CommitButton(),
    val push: PushButton? = null,
    val busy: GitBusy? = null,
    /** The outcome of the last commit or push, in words, with what to do next. */
    val outcome: GitOutcome? = null,
    val branchSheet: BranchSheetUi? = null,
) {
    val clean: Boolean get() = staged.isEmpty() && unstaged.isEmpty()
}

enum class GitBusy { Committing, Pushing, Switching, Staging }

@Immutable
data class CommitButton(val label: String = "Commit", val enabled: Boolean = false)

/** Push with its count, or Publish branch when the branch has no upstream yet. */
@Immutable
data class PushButton(val label: String, val enabled: Boolean)

@Immutable
data class GitOutcome(val text: String, val failed: Boolean)

@Immutable
data class ChangeRowUi(
    /** Relative to the repository root, as `/git/status` reports it. */
    val path: String,
    val name: String,
    val dir: String,
    val word: GitWord,
    val added: Int = 0,
    val removed: Int = 0,
    val staged: Boolean,
)

/** The branch sheet (mockup `f-branch`). */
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

    data class Stage(val row: ChangeRowUi) : FilesEvent

    data class Unstage(val row: ChangeRowUi) : FilesEvent

    data object StageAll : FilesEvent

    data object UnstageAll : FilesEvent

    data class Summary(val text: String) : FilesEvent

    data class Description(val text: String) : FilesEvent

    data object ToggleDescription : FilesEvent

    data object Commit : FilesEvent

    data object Push : FilesEvent

    data class BranchSheet(val open: Boolean) : FilesEvent

    data class BranchQuery(val query: String) : FilesEvent

    data class SwitchBranch(val name: String) : FilesEvent

    data class StartCreateBranch(val open: Boolean) : FilesEvent

    data class NewBranchName(val name: String) : FilesEvent

    data object CreateBranch : FilesEvent
}
