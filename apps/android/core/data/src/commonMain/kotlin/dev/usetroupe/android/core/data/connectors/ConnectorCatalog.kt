package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.domain.HostLink
import dev.usetroupe.android.core.data.domain.errOrNull
import dev.usetroupe.android.core.data.domain.failureText
import dev.usetroupe.android.core.data.domain.okOrNull
import dev.usetroupe.android.core.data.workspace.WorkspaceCodes
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.model.CatalogIcon
import dev.usetroupe.android.core.model.CatalogIconPayload
import dev.usetroupe.android.core.model.CatalogPage
import dev.usetroupe.android.core.model.CatalogSearchPayload
import dev.usetroupe.android.core.model.CatalogStatus
import dev.usetroupe.android.core.model.CatalogSyncPayload
import dev.usetroupe.android.core.model.Empty
import dev.usetroupe.android.core.model.WsMethods
import dev.usetroupe.android.core.net.ws.WsResult

/** The computer's copy of the public registry of connectors (`src-tauri/src/web/ws/mcp_catalog.rs`). */
class ConnectorCatalog(private val link: HostLink) {
    /**
     * One page, best match first. A blank [query] browses. [cursor] is the last page's `nextCursor`
     * and belongs to the same query.
     */
    suspend fun search(query: String = "", cursor: String? = null, limit: Int = PAGE): WorkspaceResult<CatalogPage> {
        val words = query.trim().split(WHITESPACE).filter { it.isNotEmpty() }.take(MAX_WORDS).joinToString(" ").take(MAX_QUERY)
        return link.request(WsMethods.SearchMcpCatalog, CatalogSearchPayload(words.ifEmpty { null }, cursor, limit)).answer()
    }

    suspend fun status(): WorkspaceResult<CatalogStatus> = link.request(WsMethods.GetMcpCatalogStatus, Empty).answer()

    /** Whether the computer keeps its copy up to date. */
    suspend fun setSync(on: Boolean): WorkspaceResult<CatalogStatus> =
        link.request(WsMethods.SetMcpCatalogSync, CatalogSyncPayload(on)).answer()

    /** The icon of a catalog item, or null when it has none or it did not come. */
    suspend fun icon(name: String): CatalogIcon? = link.request(WsMethods.GetMcpCatalogIcon, CatalogIconPayload(name)).okOrNull()

    private companion object {
        const val PAGE = 50
        const val MAX_QUERY = 200
        const val MAX_WORDS = 8
        val WHITESPACE = Regex("\\s+")
    }
}

/** A `/ws` answer in the shape the workspace routes give, so a screen reads one kind of failure. */
internal fun <T> WsResult<T>.answer(): WorkspaceResult<T> {
    val value = okOrNull()
    if (value != null) return WorkspaceResult.Ok(value)
    val error = errOrNull() ?: return WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, failureText().orEmpty())
    return WorkspaceResult.Failed(error.code.value, error.message)
}
