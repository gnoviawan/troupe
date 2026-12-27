package dev.usetroupe.android.feature.hosts

import java.net.URI
import java.net.URISyntaxException
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * Pure rules behind the hosts UI: one status vocabulary, relative ages, the approval code, the
 * add-host parser and host ordering. No Android types, so they run as plain JVM tests.
 *
 * Sources: `src/shared/remote-access/status.ts`, `src/renderer/lib/relative-time.ts`,
 * `src/renderer/lib/device-changes-request.ts:141`, `apps/rune/crates/client/src/device.rs:920-982`
 * (pairing link parsing) and `connect-ux/spec.md` section 6 (ordering).
 */
object HostsLogic {
    /** `status.ts:55-59`. */
    fun statusWord(status: HostStatusWord): String = when (status) {
        HostStatusWord.Online -> HostsCopy.STATUS_ONLINE
        HostStatusWord.Connecting -> HostsCopy.STATUS_CONNECTING
        HostStatusWord.Offline -> HostsCopy.STATUS_OFFLINE
        HostStatusWord.NeedsYou -> HostsCopy.STATUS_NEEDS_YOU
        HostStatusWord.NotSetUp -> HostsCopy.STATUS_NOT_SET_UP
        HostStatusWord.LinkLost -> HostsCopy.STATUS_LINK_LOST
        HostStatusWord.Off -> HostsCopy.STATUS_OFF
    }

    /** `status.ts:65-69`. */
    fun lamp(status: HostStatusWord): HostLamp = when (status) {
        HostStatusWord.Online -> HostLamp.Connection
        HostStatusWord.Connecting -> HostLamp.Spinner
        HostStatusWord.Offline -> HostLamp.Muted
        HostStatusWord.NeedsYou, HostStatusWord.LinkLost -> HostLamp.Warning
        HostStatusWord.NotSetUp -> HostLamp.None
        HostStatusWord.Off -> HostLamp.Muted
    }

    /**
     * The row's status label (`HostSwitcherRow.tsx:66-82`): the word, plus `· Last seen {rel}` when
     * an offline or unknown host has a last-seen time, or `Saved` when it never had one.
     */
    fun statusLabel(row: HostRowUi): String {
        val word = statusWord(row.status)
        return when {
            row.status == HostStatusWord.Offline && row.lastSeenLabel != null ->
                "$word · ${HostsCopy.fill(HostsCopy.LAST_SEEN, mapOf("rel" to row.lastSeenLabel))}"
            row.status == HostStatusWord.NotSetUp && row.lastSeenLabel == null -> HostsCopy.HOST_SAVED
            else -> word
        }
    }

    /**
     * Status word first, then the route in muted type; the route is never the status word. A host
     * that is retrying or failed shows why ([HostRowUi.statusDetail]) in the route's place.
     */
    fun statusLine(row: HostRowUi): String {
        val label = statusLabel(row)
        row.statusDetail?.takeIf { it.isNotBlank() }?.let { return "$label · $it" }
        val route = row.routeLabel?.takeIf { it.isNotBlank() } ?: return label
        return "$label · $route"
    }

    /** A computer's second line: "In use, connected", "Last seen today, 09:12", "Needs you". */
    fun computerLine(row: HostRowUi): String {
        val state = when (row.status) {
            HostStatusWord.Online -> if (row.isActive) "connected" else "online"
            HostStatusWord.Offline -> row.lastSeenDetail?.let { "last seen $it" } ?: "offline"
            HostStatusWord.NeedsYou -> if (row.needsPairing) "needs pairing again" else "needs you"
            else -> statusWord(row.status).lowercase(Locale.US)
        }
        val line = listOfNotNull("in use".takeIf { row.isActive }, state, row.statusDetail).joinToString(", ")
        return line.replaceFirstChar { it.titlecase(Locale.US) }
    }

    /** `lib/device-changes-request.ts:141`: a six-digit code reads as `482 913`. */
    fun formatApprovalCode(code: String): String =
        if (Regex("^\\d{6}$").matches(code)) "${code.take(3)} ${code.drop(3)}" else code

    /** `lib/relative-time.ts:11-33`: `now`, `5m`, `2h`, `3d`, `2w`, then a short date. */
    fun relativeAge(timestampMs: Long, nowMs: Long): String {
        if (timestampMs <= 0L) return ""
        val seconds = ((nowMs - timestampMs).coerceAtLeast(0L)) / 1000L
        if (seconds < 60) return "now"
        val minutes = seconds / 60
        if (minutes < 60) return "${minutes}m"
        val hours = minutes / 60
        if (hours < 24) return "${hours}h"
        val days = hours / 24
        if (days < 7) return "${days}d"
        val weeks = days / 7
        if (weeks < 8) return "${weeks}w"
        return SimpleDateFormat("MMM d, yyyy", Locale.US).format(Date(timestampMs))
    }

    /** `hooks/device-trust-helpers.ts:60-82` (`formatChangesStatusLine`). */
    fun changesStatusLine(
        status: ChangesRequestStatus,
        refusal: ChangesRefusal?,
        hostName: String?,
    ): String {
        val host = hostName ?: HostsCopy.THIS_COMPUTER
        return when (status) {
            ChangesRequestStatus.Available -> HostsCopy.fill(HostsCopy.CHANGES_AVAILABLE, mapOf("host" to host))
            ChangesRequestStatus.Asking -> HostsCopy.fill(HostsCopy.CHANGES_ASKING, mapOf("host" to host))
            ChangesRequestStatus.Requested -> HostsCopy.CHANGES_REQUESTED
            ChangesRequestStatus.Approved ->
                HostsCopy.fill(HostsCopy.CHANGES_APPROVED, mapOf("host" to host))
            ChangesRequestStatus.None -> ""
            ChangesRequestStatus.Refused -> when (refusal) {
                ChangesRefusal.Denied -> HostsCopy.fill(HostsCopy.CHANGES_DENIED, mapOf("host" to host))
                ChangesRefusal.TooSoon -> HostsCopy.CHANGES_TOO_SOON
                ChangesRefusal.HostViewOnly ->
                    HostsCopy.fill(HostsCopy.CHANGES_HOST_VIEW_ONLY, mapOf("host" to host))
                ChangesRefusal.AdminViewOnly -> HostsCopy.CHANGES_ADMIN_VIEW_ONLY
                ChangesRefusal.Busy -> HostsCopy.fill(HostsCopy.CHANGES_BUSY, mapOf("host" to host))
                ChangesRefusal.Failed, null -> HostsCopy.CHANGES_FAILED
            }
        }
    }

    /**
     * Picker order (`connect-ux/spec.md` section 6): this computer, then reachable A–Z, then
     * unreachable A–Z. The active row keeps its place and is only highlighted.
     */
    fun orderHosts(rows: List<HostRowUi>): List<HostRowUi> =
        rows.sortedWith(
            compareBy<HostRowUi>({ rank(it) }, { it.name.lowercase(Locale.US) }, { it.id }),
        )

    private fun rank(row: HostRowUi): Int = when {
        row.tag == HostTag.ThisComputer || row.tag == HostTag.ThisWindow -> 0
        row.status == HostStatusWord.Online ||
            row.status == HostStatusWord.Connecting ||
            row.status == HostStatusWord.NeedsYou ||
            row.status == HostStatusWord.LinkLost -> 1
        else -> 2
    }

    fun agentStatusWord(status: AgentStatus): String = when (status) {
        AgentStatus.Ready -> HostsCopy.AGENT_READY
        AgentStatus.Checking -> HostsCopy.AGENTS_CHECKING
        AgentStatus.NeedsSignIn -> HostsCopy.AGENT_NEEDS_SIGN_IN
        AgentStatus.NotInstalled -> HostsCopy.AGENT_NOT_INSTALLED
        AgentStatus.NeedsUv -> HostsCopy.AGENT_NEEDS_UV
        AgentStatus.NeedsNode -> HostsCopy.AGENT_NEEDS_NODE
        AgentStatus.NotAvailable -> HostsCopy.AGENT_NOT_AVAILABLE
    }

    /** `OnboardingFrame.tsx:70`. */
    fun stepLine(step: FirstRunStep): String =
        HostsCopy.fill(HostsCopy.STEP_LINE, mapOf("n" to (step.ordinal + 1).toString()))

    // -----------------------------------------------------------------------------------------
    // Add host input
    // -----------------------------------------------------------------------------------------

    /**
     * A parsed add-host input.
     *
     * A relay link (`#pair=…&host=…&key=…&spki=…&relay=…`) is the only shape an
     * end-to-end-encrypted-only host shows (`connect-relay.md` section 5.1). This parser does not
     * check that `key` is the fingerprint of `spki`: the wiring verifies it before saving, exactly
     * as `apps/rune/crates/client/src/device.rs:920-982` does.
     */
    sealed interface AddHostInput {
        data class PairingLink(
            val url: String,
            val pairingCode: String,
            val hostId: String,
            val keyFingerprint: String,
            val hostPublicSpki: String? = null,
            val relayUrl: String? = null,
        ) : AddHostInput {
            val isRelay: Boolean get() = hostPublicSpki != null && relayUrl != null
        }

        /** A bare `http://` / `https://` base URL: the phone probes `{url}/health` next. */
        data class Address(val url: String) : AddHostInput

        data object Invalid : AddHostInput
    }

    /**
     * Parse a pasted pairing link or a manual server address (`HostSwitcher.tsx:566-591`). A bare
     * host name with a dot or a port (`box.example.com`, `studio.local:8188`) gets `https://`.
     */
    fun parseAddHostInput(raw: String): AddHostInput {
        val text = raw.trim().let { if (BARE_HOST.matches(it)) "https://$it" else it }
        if (text.isEmpty()) return AddHostInput.Invalid
        if (!text.startsWith("http://", ignoreCase = true) &&
            !text.startsWith("https://", ignoreCase = true)
        ) {
            return AddHostInput.Invalid
        }
        val uri = try {
            URI(text)
        } catch (_: URISyntaxException) {
            return AddHostInput.Invalid
        }
        if (uri.host.isNullOrBlank()) return AddHostInput.Invalid
        val fragment = uri.fragment ?: return AddHostInput.Address(normalizeAddress(text))
        if (!fragment.contains("pair=")) return AddHostInput.Address(normalizeAddress(text))
        val params = fragment.split('&').mapNotNull { part ->
            val index = part.indexOf('=')
            if (index <= 0) null else part.take(index) to part.substring(index + 1)
        }.toMap()
        val code = params["pair"]?.let(::percentDecode)?.takeIf { it.isNotEmpty() }
        val hostId = params["host"]?.let(::percentDecode)?.takeIf { it.isNotEmpty() }
        val key = params["key"]?.let(::percentDecode)?.takeIf { it.isNotEmpty() }
        if (code == null || hostId == null || key == null) return AddHostInput.Invalid
        val base = text.substringBefore('#')
        return AddHostInput.PairingLink(
            url = base,
            pairingCode = code,
            hostId = hostId,
            keyFingerprint = key,
            hostPublicSpki = params["spki"]?.let(::percentDecode)?.takeIf { it.isNotEmpty() },
            relayUrl = params["relay"]?.let(::percentDecode)?.takeIf { it.isNotEmpty() },
        )
    }

    private fun normalizeAddress(text: String): String = text.substringBefore('#').trimEnd('/')

    private fun percentDecode(value: String): String =
        try {
            java.net.URLDecoder.decode(value.replace("+", "%2B"), "UTF-8")
        } catch (_: IllegalArgumentException) {
            value
        }

    /**
     * A pairing secret is 32 random bytes as base64url (`pairing.rs:394-397`), so 43 characters.
     * A pasted code may carry surrounding whitespace; anything shorter than 40 cannot be one.
     */
    private val BARE_HOST = Regex("^[A-Za-z0-9-]+(\\.[A-Za-z0-9-]+)*(\\.[A-Za-z]{2,}|:[0-9]{1,5})(:[0-9]{1,5})?(/\\S*)?$")

    fun pairingCodeValid(code: String): Boolean {
        val text = code.trim()
        return text.length in 40..64 && Regex("^[A-Za-z0-9_-]+$").matches(text)
    }
}
