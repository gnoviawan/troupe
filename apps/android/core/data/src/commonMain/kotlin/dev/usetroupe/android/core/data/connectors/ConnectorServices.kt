package dev.usetroupe.android.core.data.connectors

import dev.usetroupe.android.core.data.workspace.IpcClient
import dev.usetroupe.android.core.data.workspace.WorkspaceResult
import dev.usetroupe.android.core.data.workspace.isTooOld
import dev.usetroupe.android.core.model.Connector
import dev.usetroupe.android.core.model.ConnectorLaunch
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put

/** An answer of one of the connector routes. */
sealed interface ConnectorAnswer<out T> {
    data class Ok<T>(val value: T) : ConnectorAnswer<T>

    /** An older computer: it does not serve this to a phone. Show On and Off only, and sign in on the computer. */
    data object NotOffered : ConnectorAnswer<Nothing>

    data class Failed(val code: String, val message: String) : ConnectorAnswer<Nothing>
}

/** One tool a connector gives an agent. */
@Serializable
data class ConnectorTool(val name: String, val description: String? = null)

/** What the computer found when it tried a connector. */
sealed interface ConnectorCheck {
    data class Connected(val tools: List<ConnectorTool>) : ConnectorCheck

    data object SignInNeeded : ConnectorCheck

    data class NotConnected(val message: String?) : ConnectorCheck
}

/**
 * A sign-in that began. It ends at [redirectUri], and [ConnectorServices.finishSignIn] takes the whole
 * address. [generation] counts the sign-ins the computer has had for this server, so that a new one
 * can be told from the one before.
 */
data class ConnectorSignIn(val authUrl: String, val redirectUri: String, val generation: Long = 0) {
    // The address holds the state that ties the answer to this sign-in.
    override fun toString(): String = "ConnectorSignIn"
}

/** The logo of a connector as a `data:` address. An SVG is untrusted: draw it, never run it. */
@Serializable
data class ConnectorIcon(val dataUri: String, val source: String? = null)

/**
 * Status, tools, icons and sign-in of connectors: the routes `POST /mcp-servers/…` of the computer
 * (`src-tauri/src/web/mcp_probe_api.rs`, `mcp_oauth_api.rs`), over `http.invoke` like every other
 * workspace request. A computer that does not serve them answers [ConnectorAnswer.NotOffered].
 */
class ConnectorServices(private val http: WorkspaceHttp) {
    private val ipc = IpcClient(http)

    @Serializable
    private data class Probe(val status: String, val tools: List<ConnectorTool> = emptyList(), val error: String? = null)

    @Serializable
    private data class Icons(val icons: Map<String, ConnectorIcon?> = emptyMap())

    @Serializable
    private data class Started(val authUrl: String, val redirectUri: String, val tokenGeneration: Long = 0)

    @Serializable
    private data class SignedIn(val hasToken: Boolean = false, val tokenGeneration: Long = 0)

    /** Starts or calls [connector] once to see whether it works. It takes up to 10 seconds. */
    suspend fun check(connector: Connector): ConnectorAnswer<ConnectorCheck> =
        ipc.post("$ROUTE/probe", connector.wire(), Probe.serializer()) { probe ->
            when (probe.status) {
                "connected" -> ConnectorCheck.Connected(probe.tools)
                "authRequired" -> ConnectorCheck.SignInNeeded
                else -> ConnectorCheck.NotConnected(probe.error)
            }
        }.answer()

    /** The logos of [connectors] by id, for a [dark] or a light background. One without a logo is left out. */
    suspend fun icons(connectors: List<Connector>, dark: Boolean): ConnectorAnswer<Map<String, ConnectorIcon>> {
        val found = mutableMapOf<String, ConnectorIcon>()
        for (part in connectors.chunked(MAX_ICONS)) {
            val body = buildJsonObject {
                put("servers", JsonArray(part.map(::iconRequest)))
                put("theme", if (dark) "dark" else "light")
            }
            when (val answer = ipc.post("$ROUTE/icons", body, Icons.serializer()) { it.icons }.answer()) {
                is ConnectorAnswer.Ok -> answer.value.forEach { (id, icon) -> if (icon != null) found[id] = icon }
                is ConnectorAnswer.Failed -> return answer
                ConnectorAnswer.NotOffered -> return ConnectorAnswer.NotOffered
            }
        }
        return ConnectorAnswer.Ok(found)
    }

    /** Begins a sign-in to the server at [url]: open [ConnectorSignIn.authUrl] in the browser. */
    suspend fun startSignIn(url: String): ConnectorAnswer<ConnectorSignIn> =
        ipc.post("$ROUTE/oauth/start", server(url), Started.serializer()) { ConnectorSignIn(it.authUrl, it.redirectUri, it.tokenGeneration) }.answer()

    /** Ends a sign-in with the whole address the browser was sent to. It works once. */
    suspend fun finishSignIn(callbackUrl: String): ConnectorAnswer<Unit> {
        val body = buildJsonObject {
            put("projectId", HOST_ITSELF)
            put("callbackUrl", callbackUrl)
        }
        return ipc.unit("$ROUTE/oauth/complete", body).answer()
    }

    /** Whether [started] ended in a sign-in to the server at [url]. One from before, also an expired one, does not count. */
    suspend fun signedIn(url: String, started: ConnectorSignIn): ConnectorAnswer<Boolean> =
        ipc.post("$ROUTE/oauth/status", server(url), SignedIn.serializer()) { it.hasToken && it.tokenGeneration != started.generation }.answer()

    /** Whether the computer keeps a sign-in to the server at [url], also an expired one. */
    suspend fun keepsSignIn(url: String): ConnectorAnswer<Boolean> =
        ipc.post("$ROUTE/oauth/status", server(url), SignedIn.serializer()) { it.hasToken }.answer()

    private fun server(url: String): JsonObject = buildJsonObject {
        put("projectId", HOST_ITSELF)
        put("serverUrl", url)
    }

    private fun iconRequest(connector: Connector): JsonObject = buildJsonObject {
        put("id", connector.id)
        put("type", connector.transport.wire)
        (connector.launch as? ConnectorLaunch.Remote)?.let { put("url", it.url) }
        connector.origin?.let { put("catalogName", it.name) }
    }

    private fun <T> WorkspaceResult<T>.answer(): ConnectorAnswer<T> = when (this) {
        is WorkspaceResult.Ok -> ConnectorAnswer.Ok(value)
        is WorkspaceResult.Failed -> if (isTooOld() || code in NOT_SERVED) ConnectorAnswer.NotOffered else ConnectorAnswer.Failed(code, message)
    }

    private companion object {
        const val ROUTE = "/mcp-servers"

        /** Sign-ins belong to the computer, not to one of its projects (`mcp_oauth_api.rs`). */
        const val HOST_ITSELF = ""

        /** `mcp_probe_api.rs` reads at most this many at once. */
        const val MAX_ICONS = 64

        val NOT_SERVED = setOf("HTTP_404", "HTTP_405")
    }
}
