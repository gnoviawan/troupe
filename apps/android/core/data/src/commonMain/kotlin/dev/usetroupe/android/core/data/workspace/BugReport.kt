package dev.usetroupe.android.core.data.workspace

import dev.usetroupe.android.core.net.ws.HttpOutcome
import dev.usetroupe.android.core.net.ws.WorkspaceHttp
import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put

/**
 * The redacted diagnostics bundle the host collects for a report (`src/shared/types/bug-report.types.ts`
 * `BugReportContext`, host `src-tauri/src/diagnostics.rs`).
 */
@Serializable
data class BugReportContext(
    val appVersion: String = "",
    val os: String = "",
    val arch: String = "",
    val channel: String = "",
    val runId: String = "",
    val collectedAt: String = "",
    val logAvailable: Boolean = false,
    val logTruncated: Boolean = false,
    val logTail: String = "",
)

/** What filing the report on the computer did (`diagnostics.rs:103` `BugReportSubmitResult`). */
sealed interface BugReportOutcome {
    data class Submitted(val issueUrl: String) : BugReportOutcome

    /** `gh` is missing or signed out, the route refused this phone, or no answer came: the fallback runs. */
    data class NotFiled(val reason: String?) : BugReportOutcome
}

/**
 * The computer's bug report routes over `http.invoke`: `POST /log/diagnostics` and
 * `POST /log/report-bug` (`src-tauri/src/web/router/mod.rs:296-297`, `web/diagnostics_api.rs`),
 * both answering `IpcBody<T>`, as the web client's `lib/bug-report-api.ts` calls them.
 */
class BugReportApi(private val http: WorkspaceHttp) {
    /** Null when the computer cannot give its diagnostics to this phone. */
    suspend fun collect(): BugReportContext? =
        data(http.post("/log/diagnostics", "{}"), BugReportContext.serializer())

    suspend fun submit(title: String, body: String): BugReportOutcome {
        val request = buildJsonObject {
            put("title", title)
            put("body", body)
        }
        val result = data(http.post("/log/report-bug", request.toString()), SubmitDto.serializer())
            ?: return BugReportOutcome.NotFiled(null)
        val url = result.issueUrl
        return if (result.kind == "submitted" && url != null) BugReportOutcome.Submitted(url) else BugReportOutcome.NotFiled(result.reason)
    }

    private fun <D> data(outcome: HttpOutcome, serializer: KSerializer<D>): D? {
        val body = (outcome as? HttpOutcome.Response)?.body ?: return null
        val obj = runCatching { JSON.parseToJsonElement(body) as? JsonObject }.getOrNull() ?: return null
        if (obj["success"]?.jsonPrimitive?.booleanOrNull != true) return null
        return runCatching { JSON.decodeFromJsonElement(serializer, obj["data"] ?: JsonNull) }.getOrNull()
    }

    @Serializable
    private data class SubmitDto(val kind: String, val issueUrl: String? = null, val reason: String? = null)

    private companion object {
        val JSON = Json { ignoreUnknownKeys = true }
    }
}

/** This phone's part of a report, which the computer cannot know. */
data class PhoneDiagnostics(val appVersion: String, val os: String, val connectionLog: String)

/**
 * The report text, as the web client's `buildIssueMarkdown` (`lib/bug-report-api.ts`) writes it,
 * with this phone's version and connection log added. [host] is null when the computer gave no
 * diagnostics.
 */
object BugReportText {
    const val ISSUE_NEW_URL = "https://github.com/gnoviawan/troupe/issues/new"

    /** `ISSUE_URL_MAX_CHARS`: past it the prefill URL carries a short body. */
    const val ISSUE_URL_MAX_CHARS = 8000

    fun markdown(title: String, description: String, phone: PhoneDiagnostics, host: BugReportContext?): String = buildString {
        appendLine("## ${title.trim().ifEmpty { "Bug report" }}")
        appendLine()
        appendLine(description.trim().ifEmpty { "_No description provided._" })
        appendLine()
        appendLine("### Environment")
        appendLine()
        appendLine("- **Troupe for Android:** ${phone.appVersion} (${phone.os})")
        if (host != null) {
            appendLine("- **Troupe:** ${host.appVersion} (${host.channel})")
            appendLine("- **OS:** ${host.os} (${host.arch})")
            appendLine("- **Run ID:** ${host.runId}")
            appendLine("- **Collected:** ${host.collectedAt}")
        }
        appendLine()
        details("Phone connection log", phone.connectionLog)
        appendLine()
        when {
            host == null -> appendLine("_The computer's diagnostics were unavailable, so no host log tail is attached._")
            host.logAvailable -> details(
                if (host.logTruncated) "termul.log tail (truncated to its byte bound)" else "termul.log tail",
                host.logTail,
            )
            else -> appendLine("_The host log (termul.log) was unavailable, so no log tail is attached._")
        }
    }

    /** The prefilled `issues/new` URL; the full body when it fits, else a pointer to the clipboard. */
    fun issueUrl(title: String, body: String): String {
        val full = url(title, body)
        if (full.length <= ISSUE_URL_MAX_CHARS) return full
        return url(title, "_The full report was copied to the clipboard. Paste it into this issue to complete the report._")
    }

    private fun url(title: String, body: String) =
        "$ISSUE_NEW_URL?title=${WorkspaceHttp.encode(title)}&body=${WorkspaceHttp.encode(body)}"

    /** A collapsed block whose fence is one backtick longer than any run inside, so the log cannot close it. */
    private fun StringBuilder.details(summary: String, text: String) {
        val longest = Regex("`+").findAll(text).maxOfOrNull { it.value.length } ?: 0
        val fence = "`".repeat(maxOf(3, longest + 1))
        appendLine("<details>")
        appendLine("<summary>$summary</summary>")
        appendLine()
        appendLine("${fence}text")
        appendLine(text)
        appendLine(fence)
        appendLine()
        appendLine("</details>")
    }
}
