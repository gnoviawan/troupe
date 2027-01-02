package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.net.ws.HttpOutcome
import dev.usetroupe.android.core.net.ws.RequestFailure
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import kotlinx.serialization.KSerializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonPrimitive

/**
 * The host's `IpcBody<T>` envelope `{success, data?, error?, code?, receipt?}` over `http.invoke`
 * (`src-tauri/src/web/fs_api.rs:45-79`). Every workspace and GitHub route answers it, HTTP 200
 * even for most failures; the auth gate answers 401/403 with the same envelope.
 */
internal class IpcClient(private val http: WorkspaceHttp) {
    suspend fun <D, T> get(route: String, query: List<Pair<String, String?>>, data: KSerializer<D>, map: (D) -> T) =
        envelope(http.get(route, query), data, map)

    suspend fun <D, T> post(route: String, body: JsonObject, data: KSerializer<D>, map: (D) -> T) =
        envelope(http.post(route, body.toString()), data, map)

    suspend fun unit(route: String, body: JsonObject): WorkspaceResult<Unit> =
        envelope(http.post(route, body.toString()), JsonElement.serializer()) {}

    /**
     * A ledgered write. An answer that never arrived, or an `in_progress` receipt (the first run
     * is still going), is sent again with the same [id]; the host's ledger runs the write once
     * (`command_ledger/http.rs:183-218`).
     */
    suspend fun <D, T> ledgered(route: String, body: JsonObject, id: String, data: KSerializer<D>, map: (D) -> T): WorkspaceResult<T> {
        repeat(LEDGER_ATTEMPTS) {
            val outcome = http.post(route, body.toString(), commandId = id)
            val lost = (outcome is HttpOutcome.Unreachable && outcome.failure != RequestFailure.NotConnected) || inProgress(outcome)
            if (!lost) return envelope(outcome, data, map)
        }
        return WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, UNREACHABLE_TEXT)
    }

    private fun inProgress(outcome: HttpOutcome): Boolean {
        if (outcome !is HttpOutcome.Response) return false
        val obj = runCatching { JSON.parseToJsonElement(outcome.body) as? JsonObject }.getOrNull() ?: return false
        return obj["receipt"]?.jsonPrimitive?.contentOrNull == "in_progress"
    }

    /** `data` on success, `{error, code}` otherwise, on any status. */
    fun <D, T> envelope(outcome: HttpOutcome, data: KSerializer<D>, map: (D) -> T): WorkspaceResult<T> {
        val obj = when (val parsed = parse(outcome)) {
            is Parsed.Body -> parsed.json as? JsonObject ?: return malformed()
            is Parsed.Fail -> return parsed.failure
        }
        val success = obj["success"]?.jsonPrimitive?.booleanOrNull ?: return malformed()
        if (!success) return failure(obj, (outcome as HttpOutcome.Response).status)
        return runCatching { WorkspaceResult.Ok(map(JSON.decodeFromJsonElement(data, obj["data"] ?: JsonNull))) }
            .getOrElse { malformed() }
    }

    private sealed interface Parsed {
        data class Body(val json: JsonElement) : Parsed

        data class Fail(val failure: WorkspaceResult.Failed) : Parsed
    }

    private fun parse(outcome: HttpOutcome): Parsed = when (outcome) {
        is HttpOutcome.Unreachable -> Parsed.Fail(WorkspaceResult.Failed(WorkspaceCodes.UNREACHABLE, UNREACHABLE_TEXT))
        is HttpOutcome.Refused -> Parsed.Fail(WorkspaceResult.Failed(outcome.code, outcome.message))
        is HttpOutcome.Response -> runCatching { Parsed.Body(JSON.parseToJsonElement(outcome.body)) }.getOrElse {
            // Axum's own rejections (415, 400, 422) answer plain text.
            Parsed.Fail(WorkspaceResult.Failed("HTTP_${outcome.status}", outcome.body.take(200).ifBlank { "HTTP ${outcome.status}" }))
        }
    }

    private fun failure(obj: JsonObject, status: Int): WorkspaceResult.Failed {
        val code = (obj["code"] as? JsonPrimitive)?.contentOrNull ?: "HTTP_$status"
        val message = (obj["error"] as? JsonPrimitive)?.contentOrNull ?: code
        return WorkspaceResult.Failed(code, message)
    }

    private fun malformed() = WorkspaceResult.Failed(WorkspaceCodes.MALFORMED, "The computer sent an answer this app could not read.")

    companion object {
        private const val LEDGER_ATTEMPTS = 3
        val JSON = Json {
            ignoreUnknownKeys = true
            coerceInputValues = true
            explicitNulls = false
        }
        const val UNREACHABLE_TEXT = "The computer did not answer."
    }
}
