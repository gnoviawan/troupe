package dev.usetroupe.android.core.net.ws

import dev.usetroupe.android.core.model.WsRequestType
import kotlin.math.min
import kotlin.math.pow
import kotlin.random.Random

/**
 * Client timers, in ms. Defaults are the React client's (`src/renderer/lib/acp-transport/
 * ws-transport-timing.ts`), which Rune shares (`apps/rune/crates/client/src/link.rs:8-36`).
 * Tests shrink them; production keeps the defaults.
 */
data class WsTiming(
    /** Upgrade + E2EE + `authenticate` per socket (`ws-transport-timing.ts:19`, `:94`). */
    val handshakeMs: Long = 10_000,
    /** Wait for `authChallenge` after the socket opens (`device-auth.ts:45`; Rune `ws.rs:168`). */
    val challengeWaitMs: Long = 2_000,
    /** Generic request budget (`ws-transport-timing.ts:16`). */
    val requestMs: Long = 60_000,
    /** `watch` reply budget (`watch-client.ts:20`). */
    val watchMs: Long = 10_000,
    /** Backoff floor and ceiling (`ws-transport-timing.ts:21-22`). */
    val backoffBaseMs: Long = 500,
    val backoffMaxMs: Long = 8_000,
    /** The delay is scaled by a uniform factor in `1 ± jitter` (`ws-transport-timing.ts:24`). */
    val backoffJitter: Double = 0.25,
    /**
     * The attempt counter resets only after this long up: shorter than the ~47 s tunnel cut seen
     * on phones, longer than the 15 s terminal re-attach (`ws-transport-timing.ts:25-32`, #1621).
     */
    val stableMs: Long = 20_000,
    /** Rate limit on wake-signal reconnects (`ws-transport-timing.ts:34`). */
    val expediteMinIntervalMs: Long = 1_000,
    /**
     * Host silence that starts a probe: 2.5 x the 10 s heartbeat (`liveness.ts:111-116`;
     * host `watchdog.rs:15-19`). Skipped while backgrounded.
     */
    val silenceMs: Long = 25_000,
    /** How long a probe `ping` may go without any host frame (`ws-transport-timing.ts:37`; `link.rs` `PROBE_S`). */
    val probeMs: Long = 5_000,
    /**
     * Keepalive `ping` cadence while foreground, under the host's 75 s idle close
     * (`ws-transport.ts:295-304`; host `watchdog.rs:21-27`). OkHttp's protocol ping alone does
     * not survive proxies that strip it (protocol.md §1.6).
     */
    val pingEveryMs: Long = 30_000,
    /** Per-session `subscribe` no-progress bound, re-armed by replay frames (`ws-transport-timing.ts:39-44`). */
    val resubscribeNoProgressMs: Long = 15_000,
    /** Total cap for one progressing subscribe (`ws-transport-timing.ts:47`). */
    val subscribeMaxMs: Long = 300_000,
    /** `get_auth_status` cadence while pending approval (Rune `ws.rs:170`, connect-relay §1.3). */
    val approvalPollMs: Long = 1_000,
    /** How long a command stays in the journal (`command-journal.ts:31-35`), see [retentionMs]. */
    val journalRetentionMs: Long = 600_000,
    /** Resend ladder for an uncertain command answer (`command-engine.ts:77-80`). */
    val commandRetryMs: List<Long> = listOf(1_000, 2_000, 4_000),
    /** Pause before asking again about a command that still runs. The host itself holds each answer up to 25 s (`command_ledger/admission.rs`). */
    val receiptRetryMs: Long = 2_000,
    /** Per-session subscribe retry: 1 s doubling to 30 s (`ws-session-retry.ts:12-15`). */
    val sessionRetryBaseMs: Long = 1_000,
    val sessionRetryMaxMs: Long = 30_000,
) {
    /**
     * The reply budget for one request type: at least the host's own bound
     * (`ws-transport-timing.ts:66-95`). `null` = no timer: `send_prompt` answers when the turn
     * ends and `prompt_complete` stays authoritative (protocol.md §3.7), and `authenticate_agent`
     * when the person has signed in.
     */
    fun replyBudgetMs(type: WsRequestType): Long? = when (type.value) {
        "send_prompt", "authenticate_agent" -> null
        "authenticate" -> handshakeMs
        "watch", "unwatch" -> watchMs
        "create_session", "load_session", "resume_session", "list_acp_catalog" -> 90_000
        "spawn_agent", "import_agent_session", "start_antigravity_account_login" -> 150_000
        "check_antigravity_usage" -> 210_000
        "install_acp_agent" -> 330_000
        "http.invoke" -> 200_000
        else -> requestMs
    }

    /** How long a command may stay unanswered; `null` = as long as it takes, for the one that waits for a person. */
    fun retentionMs(type: WsRequestType): Long? = if (type.value == "authenticate_agent") null else journalRetentionMs

    /** `min(base * 2^attempt, max) * (1 ± jitter)` (`ws-transport-timing.ts:54-63`). */
    fun backoffMs(attempt: Int, random: Random): Long {
        val exp = min(backoffBaseMs.toDouble() * 2.0.pow(attempt.coerceIn(0, 30)), backoffMaxMs.toDouble())
        val factor = 1.0 + backoffJitter * (random.nextDouble() * 2.0 - 1.0)
        return (exp * factor).toLong().coerceAtLeast(0)
    }

    /** The delay before per-session retry [failures] (1-based). */
    fun sessionRetryMs(failures: Int): Long =
        min(sessionRetryBaseMs * (1L shl (failures - 1).coerceIn(0, 20)), sessionRetryMaxMs)
}
