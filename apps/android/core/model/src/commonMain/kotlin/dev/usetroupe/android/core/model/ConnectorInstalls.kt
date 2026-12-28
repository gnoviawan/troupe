@file:OptIn(ExperimentalSerializationApi::class)

package dev.usetroupe.android.core.model

import kotlinx.serialization.EncodeDefault
import kotlinx.serialization.ExperimentalSerializationApi
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonElement

// The connector catalog and installs. The wire is `src/shared/types/mcp-catalog.types.ts`,
// `src/shared/types/mcp-install.types.ts` and `src-tauri/src/web/ws/mcp_catalog.rs`; an agent's own
// install request is `src-tauri/src/acp/host_mcp/parent/mcp_install/mod.rs`.

/** `search_mcp_catalog` request. The host reads at most 200 characters and 8 words of [query]. */
@Serializable
data class CatalogSearchPayload(val query: String? = null, val cursor: String? = null, val limit: Int? = null)

/** `search_mcp_catalog` reply. [nextCursor] asks for the next page of the same query. */
@Serializable
data class CatalogPage(
    val updatedAt: String? = null,
    /** The small list the app ships with, before the computer has read the registry. */
    val sample: Boolean = false,
    val items: List<CatalogItem>,
    val nextCursor: String? = null,
    val total: Int = 0,
)

/** One row of the catalog (`mcp-catalog.types.ts` `McpCatalogRow`). [name] is its id. */
@Serializable
data class CatalogItem(
    val name: String,
    val title: String? = null,
    val description: String = "",
    val version: String,
    /** `active` or `deprecated`. */
    val status: String = "active",
    /** `installable`, `needs-runtime`, `unsupported` or `source-only`. */
    val state: String,
    /** Why it cannot be installed; null when it can. */
    val reason: CatalogReason? = null,
    /** What an install uses; null when there is nothing to install. */
    val defaultOption: InstallChoice? = null,
    val repositoryUrl: String? = null,
    val hasIcon: Boolean = false,
) {
    /**
     * What a person calls it: the title, else the last part of the name. When that part only says what
     * every row is ("mcp"), or repeats its maker ("vercel-mcp"), it is the maker's: `com.notion/mcp` is "Notion".
     */
    val label: String
        get() {
            title?.takeIf { it.isNotBlank() }?.let { return it }
            val last = name.substringAfterLast('/')
            // The first part is the end of a web address ("com"), which is nobody's name.
            val maker = name.substringBefore('/', "").split('.').drop(1).lastOrNull { it.telling().isNotEmpty() } ?: return last
            val telling = last.telling()
            if (telling.isNotEmpty() && telling != maker.telling()) return last
            return maker.replace('-', ' ').replaceFirstChar(Char::uppercaseChar)
        }
}

/** The words of a part of a name that set it apart from the others. */
private fun String.telling(): List<String> = lowercase().split('-', '_').filter { it !in SAYS_NOTHING }

private val SAYS_NOTHING = setOf("", "mcp", "server", "remote", "www")

/** Why something cannot be installed: a [code] and the detail that goes with it. */
@Serializable
data class CatalogReason(
    val code: String,
    val runtime: String? = null,
    val transport: String? = null,
    val runtimeHint: String? = null,
    val name: String? = null,
    val registryType: String? = null,
    val registry: String? = null,
    val field: String? = null,
    val command: String? = null,
    val argument: String? = null,
)

/** `get_mcp_catalog_status` and `set_mcp_catalog_sync` reply. */
@Serializable
data class CatalogStatus(
    val updatedAt: String? = null,
    val sample: Boolean = false,
    val servers: Int = 0,
    val sync: CatalogSync,
)

/** What the computer's copy of the registry is doing: `disabled`, `idle`, `syncing` or `failed`. */
@Serializable
data class CatalogSync(
    val state: String,
    val full: Boolean? = null,
    val fetched: Int? = null,
    val error: String? = null,
    val retryAt: String? = null,
)

@Serializable
data class CatalogSyncPayload(val enabled: Boolean)

/** `get_mcp_catalog_icon` request; an item without one answers `NOT_FOUND`. */
@Serializable
data class CatalogIconPayload(val name: String)

/** An icon as the host serves it. An SVG is untrusted: draw it, never run it. */
@Serializable
data class CatalogIcon(val contentType: String, val base64: String)

/** What to install: a catalog item at a version. */
@Serializable
data class InstallSource(val name: String, val version: String, @EncodeDefault val kind: String = CATALOG) {
    companion object {
        const val CATALOG: String = "catalog"
    }
}

/** Which way of running an item: the [index]th of its `remote` or `package` options. */
@Serializable
data class InstallChoice(val kind: String, val index: Int)

/** `describe_mcp_install` request. */
@Serializable
data class InstallDescribePayload(val source: InstallSource, val choice: InstallChoice? = null)

/** `describe_mcp_install` reply: [form] when [outcome] is `form`, [reason] when it is `unsupported`. */
@Serializable
data class InstallDescribeReply(val outcome: String, val form: InstallForm? = null, val reason: CatalogReason? = null)

/**
 * The fields to fill in. The wire's `source` is left out on purpose: for an install from pasted
 * JSON it is the pasted text, which can hold a secret.
 */
@Serializable
data class InstallForm(val choice: InstallChoice? = null, val title: String, val fields: List<InstallField> = emptyList())

/** One field (`mcp-install.types.ts` `McpInstallField`). A secret one is sent only with the approval. */
@Serializable
data class InstallField(
    val id: String,
    val label: String,
    val isRequired: Boolean = false,
    val isSecret: Boolean = false,
    /** `string`, `number`, `boolean` or `filepath`. */
    val format: String = "string",
    val choices: List<String>? = null,
    @SerialName("default") val initial: String? = null,
    val placeholder: String? = null,
    val description: String? = null,
)

/** `plan_mcp_install` request. [inputs] are the fields that are not secret, by field id. */
@Serializable
data class InstallPlanPayload(val source: InstallSource, val choice: InstallChoice? = null, val inputs: Map<String, String>)

/** `plan_mcp_install` reply: [plan] when [outcome] is `plan`, [reason] when it is `unsupported`. */
@Serializable
data class InstallPlanReply(val outcome: String, val plan: InstallPlan? = null, val reason: CatalogReason? = null)

/** What will be installed, bound to this connection and good for one approval until [expiresAt]. */
@Serializable
data class InstallPlan(
    val planId: String,
    val name: String,
    val expiresAt: String,
    val consentView: InstallReview,
    val launchDigest: String,
)

/**
 * What the reader approves (`McpConsentView`): exactly what will run or be called. A secret the
 * reader types is never in it. [warnings] are codes such as `runs-local-code`.
 */
@Serializable
data class InstallReview(
    val transport: String,
    val command: String? = null,
    val argv: List<String> = emptyList(),
    val url: String? = null,
    val env: List<InstallReviewValue> = emptyList(),
    val headers: List<InstallReviewValue> = emptyList(),
    val hostMounts: List<InstallMount> = emptyList(),
    val warnings: List<String> = emptyList(),
    val provenance: InstallProvenanceView? = null,
) {
    // A template can carry a value of the reader's own, so only the shape is printed.
    override fun toString(): String = "InstallReview($transport, warnings=$warnings)"
}

/** One value of the review. [value] is null when the whole of it is a secret the reader types. */
@Serializable
data class InstallReviewValue(
    val name: String,
    val value: String? = null,
    val isSecret: Boolean = false,
    /** `registry`, `user` or `file`. */
    val origin: String = "registry",
) {
    override fun toString(): String = "InstallReviewValue($name, secret=$isSecret, $origin)"
}

/** A folder of the computer a container gets to see. */
@Serializable
data class InstallMount(val hostPath: String, val sensitive: Boolean = false)

/** Who publishes the item. */
@Serializable
data class InstallProvenanceView(
    val namespace: InstallNamespace,
    val repositoryUrl: String? = null,
    val version: String,
    val mutableTag: Boolean = false,
    val snapshotFetchedAt: String? = null,
)

/** `github` with an [account], or `domain` with a [domain] its owner proved. */
@Serializable
data class InstallNamespace(val kind: String, val account: String? = null, val domain: String? = null)

/** `commit_mcp_install` request: the approval, once for each plan. [secretValues] are by field id. */
@Serializable
data class InstallCommitPayload(val planId: String, val launchDigest: String, val secretValues: Map<String, String>) {
    override fun toString(): String = "InstallCommitPayload($planId, secrets=${secretValues.keys})"
}

/** `commit_mcp_install` reply. The host saves nothing: the client writes the entry into the list. */
@Serializable
data class InstallCommitReply(
    val name: String,
    val config: InstallConfig,
    val secrets: List<InstallSecret> = emptyList(),
    val provenance: InstallProvenance? = null,
    val launchDigest: String,
) {
    override fun toString(): String = "InstallCommitReply($name)"
}

/** `McpResolvedConfig`: [command] and [args] for `stdio`, [url] for `http` and `sse`. */
@Serializable
data class InstallConfig(
    val transport: String,
    val command: String? = null,
    val args: List<String> = emptyList(),
    val env: List<InstallSlot> = emptyList(),
    val url: String? = null,
    val headers: List<InstallSlot> = emptyList(),
) {
    override fun toString(): String = "InstallConfig($transport)"
}

@Serializable
data class InstallSlot(val name: String, val isSecret: Boolean = false)

/** The value of an environment variable (`env`) or a header (`header`). */
@Serializable
data class InstallSecret(val slot: String, val name: String, val value: String) {
    override fun toString(): String = "InstallSecret($slot, $name)"
}

@Serializable
data class InstallProvenance(
    val name: String,
    val version: String,
    val kind: String,
    val index: Int,
    val repositoryId: String? = null,
)

/** `cancel_mcp_install` request. */
@Serializable
data class InstallCancelPayload(val planId: String)

/** What the reader chose on an agent's install request (`mcp-install-request.ts` `McpInstallDecisionName`). */
@Serializable
enum class InstallDecision {
    @SerialName("decline")
    Decline,

    /** Ask for a fresh review of [AnswerInstallPayload.inputs]; the host sends the request again with it. */
    @SerialName("preview")
    Preview,

    @SerialName("approve")
    Approve,
}

/** `answer_mcp_install` request (`src-tauri/src/web/ws/subscribe.rs` `handle_answer_mcp_install`). Reply `{}`. */
@Serializable
data class AnswerInstallPayload(
    val requestId: String,
    val sessionId: SessionId,
    val decision: InstallDecision,
    val inputs: Map<String, String>? = null,
    val secretValues: Map<String, String>? = null,
    val planId: String? = null,
    val launchDigest: String? = null,
) {
    override fun toString(): String = "AnswerInstallPayload($requestId, $decision, secrets=${secretValues?.keys.orEmpty()})"
}

/** What is left to do after an install, such as adding a runtime. [message] is the host's sentence. */
@Serializable
data class InstallNextStep(val kind: String, val runtime: String? = null, val message: String = "")

/** Types `pendingMcpInstalls`; one this app cannot read is left out, and the others still show. */
fun List<JsonElement>.installRequests(): List<SessionEvent.InstallRequested> =
    mapNotNull { SessionEvents.decode(WsEventType.McpInstallRequest, it) as? SessionEvent.InstallRequested }
