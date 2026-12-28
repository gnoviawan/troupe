package dev.usetroupe.android.core.model

import kotlinx.serialization.Serializable

/**
 * `http.invoke` request (`crates/troupe-protocol/src/ws/http_bridge.rs` `HttpInvokeRequest`): one
 * workspace HTTP request carried inside `/ws`. The host replays it through its own router with the
 * socket's signed-in device attached (`src-tauri/src/web/ws/http_invoke.rs`), so the route guards
 * and the command ledger run as for a direct request.
 *
 * [path] is path and query; only the workspace prefixes (`/fs/`, `/git/`, `/worktree/`,
 * `/projects`, `/project/`, `/search/`, `/github/`) are served. [headers] are lower-case and only
 * `accept`, `content-type`, `if-match`, `if-none-match`, `range` and `x-command-id` are forwarded.
 * [bodyB64] is standard base64, at most 1 MiB before encoding.
 */
@Serializable
data class HttpInvokeRequest(
    val method: String,
    val path: String,
    val headers: Map<String, String> = emptyMap(),
    val bodyB64: String? = null,
) {
    // The body of a connector route holds the connector's secrets.
    override fun toString(): String = "HttpInvokeRequest($method $path, body=${bodyB64?.length ?: 0})"
}

/**
 * `http.invoke` reply (`http_bridge.rs` `HttpInvokeReply`): the route's own status, its allowed
 * response headers and its body in standard base64 (at most 3 MiB before encoding).
 */
@Serializable
data class HttpInvokeReply(
    val status: Int,
    val headers: Map<String, String> = emptyMap(),
    val bodyB64: String = "",
)
