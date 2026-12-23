package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.nullable
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/**
 * A chat link's title and favicon (`LinkPreview`, `src/shared/types/ipc.types.ts:323-339`;
 * `src-tauri/src/link_preview/mod.rs`). [iconDataUri] is a `data:<mime>;base64,…` favicon.
 */
@Serializable
data class LinkPreviewData(
    val url: String,
    val title: String? = null,
    val siteName: String? = null,
    val iconDataUri: String? = null,
)

/**
 * `POST /link/preview` with `{url}` over `http.invoke` (`src-tauri/src/web/link_preview_api.rs`),
 * answering `IpcBody<Option<LinkPreview>>`, as the web client's `lib/link-preview-api.ts` posts
 * it. The host only fetches public http(s) addresses. Every failure, transport included, is null:
 * "show the plain link".
 */
class LinkPreviewApi(http: WorkspaceHttp) {
    private val ipc = IpcClient(http)

    suspend fun resolve(url: String): LinkPreviewData? {
        val body = buildJsonObject { put("url", url) }
        return (ipc.post("/link/preview", body, LinkPreviewData.serializer().nullable) { it } as? WorkspaceResult.Ok)?.value
    }
}
