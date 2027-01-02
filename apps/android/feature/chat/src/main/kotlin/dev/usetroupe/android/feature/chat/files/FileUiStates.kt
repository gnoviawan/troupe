package dev.usetroupe.android.feature.chat.files

import androidx.compose.runtime.Immutable
import dev.usetroupe.android.feature.chat.work.ChangedFileStatus
import dev.usetroupe.android.feature.chat.work.DiffLine

/** A file's Git state for the viewer strip (`Modified · +18 −4 · See changes`). */
@Immutable
data class FileGitStrip(val status: ChangedFileStatus, val added: Int, val removed: Int, val staged: Boolean)

/** What the viewer can show of a file (mockup `f-viewer`, `f-markdown`). */
sealed interface FileBody {
    data object Loading : FileBody

    /** A text file: [language] picks the chat highlighter's lexer, null for plain text. */
    data class Text(val text: String, val language: String?, val markdown: Boolean) : FileBody

    /** Binary, too large, missing or unreadable: the PWA's `UnsupportedFileView` headlines. */
    data class Unsupported(val headline: String, val detail: String?, val canRetry: Boolean = false) : FileBody
}

enum class MarkdownMode { Preview, Source }

/** Saving state in the editor's title: "Not saved", "Saving…", "Saved". */
enum class SaveState { Clean, Dirty, Saving, Saved }

/**
 * The host saved a newer version while this phone edited (`/fs/write` answered
 * `PRECONDITION_FAILED`, `precondition.rs:145-157`). [theirs] and [mine] are what each side changed
 * against the text the editor opened with, a few lines each (mockup `f-conflict`).
 */
@Immutable
data class ConflictUi(
    val computer: String,
    val theirs: List<DiffLine>,
    val theirsLine: Int?,
    val mine: List<DiffLine>,
    val mineLine: Int?,
    val resolving: Boolean = false,
)

/** The editor (mockup `f-editor`): the draft lives here so Save, undo and the conflict see it. */
@Immutable
data class EditorUi(
    val draft: String,
    val save: SaveState,
    val canUndo: Boolean = false,
    val canRedo: Boolean = false,
    val conflict: ConflictUi? = null,
    /** Back with unsaved changes asks first. */
    val confirmLeave: Boolean = false,
    /** A save that failed for a reason other than a conflict. */
    val error: String? = null,
)

/**
 * One open file. [folder] is its folder relative to the project root ("troupe-web/src/settings"),
 * shown under the name. [readOnlyReason] disables Edit when the computer refuses writes.
 */
@Immutable
data class FileViewUiState(
    val path: String,
    val name: String,
    val folder: String,
    val body: FileBody = FileBody.Loading,
    val mode: MarkdownMode = MarkdownMode.Preview,
    val wrap: Boolean = true,
    val git: FileGitStrip? = null,
    val editor: EditorUi? = null,
    val readOnlyReason: String? = null,
    /** The line a search hit or link asked for, 1-based. */
    val focusLine: Int? = null,
)

sealed interface FileViewEvent {
    data object Back : FileViewEvent

    data class Mode(val mode: MarkdownMode) : FileViewEvent

    data object ToggleWrap : FileViewEvent

    data object SeeChanges : FileViewEvent

    data object Edit : FileViewEvent

    data class Draft(val text: String) : FileViewEvent

    data object Undo : FileViewEvent

    data object Redo : FileViewEvent

    data object Save : FileViewEvent

    /** Back from the editor: leaves at once when clean, after the save while one runs, else asks ([EditorUi.confirmLeave]). */
    data object CloseEditor : FileViewEvent

    data object SaveAndClose : FileViewEvent

    data object DiscardAndClose : FileViewEvent

    data object CancelClose : FileViewEvent

    data object KeepMine : FileViewEvent

    data object UseTheirs : FileViewEvent

    data object Mention : FileViewEvent

    data object CopyPath : FileViewEvent

    /** A relative link in the Markdown preview, resolved against this file's folder. */
    data class OpenLink(val target: String, val line: Int? = null) : FileViewEvent

    data class OpenUrl(val url: String) : FileViewEvent

    data object Retry : FileViewEvent
}

/** Search across the checkout: names first, then text (mockup `f-search`). */
enum class SearchFilter { All, Files, Text }

@Immutable
data class SearchFileHitUi(val path: String, val name: String, val dir: String, val status: ChangedFileStatus? = null)

@Immutable
data class SearchLineUi(val line: Int, val text: String)

@Immutable
data class SearchTextHitUi(val path: String, val name: String, val dir: String, val lines: List<SearchLineUi>)

@Immutable
data class FileSearchUiState(
    val query: String = "",
    val filter: SearchFilter = SearchFilter.All,
    val matchCase: Boolean = false,
    val searching: Boolean = false,
    val files: List<SearchFileHitUi> = emptyList(),
    val text: List<SearchTextHitUi> = emptyList(),
    val matchCount: Int = 0,
    val truncated: Boolean = false,
    val error: String? = null,
)

sealed interface FileSearchEvent {
    data object Back : FileSearchEvent

    data class Query(val query: String) : FileSearchEvent

    data class Filter(val filter: SearchFilter) : FileSearchEvent

    data object ToggleMatchCase : FileSearchEvent

    data class Open(val path: String, val line: Int?) : FileSearchEvent
}

/** Git history of the project's checkout (mockup `f-history`). */
enum class HistoryScope { ThisBranch, AllBranches }

@Immutable
data class CommitRowUi(
    val hash: String,
    val shortHash: String,
    val subject: String,
    val author: String,
    val time: String,
    /** Short labels: "main", "origin/main", "v0.7.0". */
    val refs: List<String> = emptyList(),
    val isHead: Boolean = false,
)

@Immutable
data class HistoryUiState(
    val title: String = "Git history",
    val subtitle: String? = null,
    val scope: HistoryScope = HistoryScope.ThisBranch,
    val loading: Boolean = true,
    val rows: List<CommitRowUi> = emptyList(),
    val query: String = "",
    val searching: Boolean = false,
    /** "Showing the latest 200" when more may exist. */
    val footer: String? = null,
    val canLoadMore: Boolean = false,
    val empty: String? = null,
    val error: String? = null,
)

sealed interface HistoryEvent {
    data object Back : HistoryEvent

    data class Scope(val scope: HistoryScope) : HistoryEvent

    data class Query(val query: String) : HistoryEvent

    data class ToggleSearch(val open: Boolean) : HistoryEvent

    data object LoadMore : HistoryEvent

    data class Open(val hash: String) : HistoryEvent
}

/** One commit (mockup `f-commit`). */
@Immutable
data class CommitFileUi(
    val path: String,
    val oldPath: String?,
    val name: String,
    val dir: String,
    val status: ChangedFileStatus,
    val added: Int?,
    val removed: Int?,
)

@Immutable
data class CommitUiState(
    val hash: String,
    val shortHash: String = hash.take(7),
    val subtitle: String? = null,
    val loading: Boolean = true,
    val subject: String = "",
    val body: String = "",
    val author: String = "",
    val time: String = "",
    val parent: String? = null,
    val files: List<CommitFileUi> = emptyList(),
    val filesTruncated: Boolean = false,
    val added: Int = 0,
    val removed: Int = 0,
    /** The file expanded in place, and its lines once read (null while loading). */
    val expanded: String? = null,
    val expandedLines: List<DiffLine>? = null,
    val expandedNote: String? = null,
    val copied: Boolean = false,
    val error: String? = null,
)

sealed interface CommitEvent {
    data object Back : CommitEvent

    data class Toggle(val path: String) : CommitEvent

    data class OpenFull(val path: String) : CommitEvent

    data object CopyHash : CommitEvent

    data class OpenParent(val hash: String) : CommitEvent
}
