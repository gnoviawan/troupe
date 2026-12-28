package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.github.GithubAuth
import dev.usetroupe.android.core.data.github.GithubCheckLog
import dev.usetroupe.android.core.data.github.GithubChecks
import dev.usetroupe.android.core.data.github.GithubContext
import dev.usetroupe.android.core.data.github.GithubItemDetail
import dev.usetroupe.android.core.data.github.GithubItemKind
import dev.usetroupe.android.core.data.github.GithubList
import dev.usetroupe.android.core.data.github.GithubListFilter
import dev.usetroupe.android.core.data.github.GithubMergeMethod
import dev.usetroupe.android.core.data.github.GithubRepo
import dev.usetroupe.android.core.data.github.GithubRepoMeta
import dev.usetroupe.android.core.data.github.GithubStateAction
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.design.ToastMessage
import dev.usetroupe.android.feature.chat.github.GithubComposerUi
import dev.usetroupe.android.feature.projects.github.GithubSegment

/** Where the GitHub tab sends the app. */
sealed interface GithubNav {
    data class OpenItem(val kind: GithubItemKind, val number: Long) : GithubNav

    data class OpenChecks(val number: Long) : GithubNav

    data object OpenProjects : GithubNav

    data object Back : GithubNav

    data class Copy(val text: String) : GithubNav

    data class OpenUrl(val url: String) : GithubNav

    /** The sign-in happens in a terminal on the computer: open one and type [command]. */
    data class SignIn(val command: String) : GithubNav

    /** A new chat in the project with [draft] as its editable first message. */
    data class HandOff(val projectId: String, val draft: String) : GithubNav
}

internal data class ListDoc(val list: GithubList? = null, val error: WorkspaceResult.Failed? = null, val loading: Boolean = false)

internal data class ItemKey(val kind: GithubItemKind, val number: Long)

internal data class ItemDoc(
    val detail: GithubItemDetail? = null,
    val error: String? = null,
    val loading: Boolean = false,
    val mergeSheet: Boolean = false,
    val merging: Boolean = false,
    val composer: GithubComposerUi? = null,
    val handOffs: Boolean = false,
    val stateBusy: Boolean = false,
    val toast: ToastMessage? = null,
    /** What Undo sends: the opposite of the last close. It outlives [toast], which is gone before its action comes. */
    val undo: GithubStateAction? = null,
)

internal data class LogDoc(val log: GithubCheckLog? = null, val error: String? = null)

internal data class ChecksDoc(
    val checks: GithubChecks? = null,
    val error: String? = null,
    val loading: Boolean = false,
    val logs: Map<Long, LogDoc> = emptyMap(),
    val othersExpanded: Boolean = false,
    val copied: String? = null,
)

/** Everything the GitHub tab holds for one checkout. A new checkout starts a new model. */
internal data class GithubModel(
    val checkout: Checkout? = null,
    val context: GithubContext? = null,
    val contextError: WorkspaceResult.Failed? = null,
    val checking: Boolean = false,
    val segment: GithubSegment = GithubSegment.Pulls,
    val chips: GithubChips = GithubChips(),
    val searchOpen: Boolean = false,
    /** What is typed; the lists follow [GithubChips.search] a moment later. */
    val search: String = "",
    val lists: Map<GithubListFilter, ListDoc> = emptyMap(),
    val refreshing: Boolean = false,
    val meta: GithubRepoMeta? = null,
    val metaError: String? = null,
    val items: Map<ItemKey, ItemDoc> = emptyMap(),
    val checks: Map<Long, ChecksDoc> = emptyMap(),
    val method: GithubMergeMethod = GithubMergeMethod.Squash,
    val refusedWrites: Boolean = false,
) {
    val repoReady: Boolean
        get() = context != null && context.auth is GithubAuth.Connected && context.repo is GithubRepo.Resolved
}
