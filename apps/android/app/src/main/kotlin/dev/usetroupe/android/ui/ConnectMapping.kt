package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.feature.hosts.ConnectCopy
import dev.usetroupe.android.feature.hosts.DevicePendingStatus
import dev.usetroupe.android.feature.hosts.DevicePendingUiState
import dev.usetroupe.android.feature.hosts.HostRowUi
import dev.usetroupe.android.feature.hosts.HostStatusWord
import dev.usetroupe.android.feature.hosts.OfflineHostChatsUi
import dev.usetroupe.android.feature.hosts.OfflineHostUiState
import dev.usetroupe.android.feature.hosts.OfflineWhy
import dev.usetroupe.android.feature.hosts.PairedUiState
import dev.usetroupe.android.feature.hosts.ReconnectEscalation
import dev.usetroupe.android.feature.hosts.ReconnectEscalation.Stage
import dev.usetroupe.android.feature.hosts.ReconnectStripUi
import dev.usetroupe.android.feature.hosts.RemotePolicyOffUiState
import dev.usetroupe.android.session.LinkState

/**
 * How the shown host's connection maps onto the connect screens (mockup flow A). Pure, so each
 * screen's state is testable without a socket. The sources:
 * - [LinkState] of the shown host (`session/LinkState.kt`, projected from `HostSessionState`);
 * - the reconnect clock ([ReconnectClock]) the hosts ViewModel runs while the link is reconnecting;
 * - the saved hosts and their picker rows (`ShellMapping.hostRow`, which folds in the Connect fleet).
 */
object ConnectMapping {
    /** What the hosts ViewModel knows about the shown host when it picks the cover. */
    data class Shown(
        val host: SavedHost?,
        val link: LinkState?,
        val stage: Stage = Stage.Quiet,
        val rows: List<HostRowUi> = emptyList(),
        val deviceName: String = "",
        val pendingSinceMs: Long? = null,
        val local: CoverLocal = CoverLocal(),
    )

    /** Screen-local cover state: an open failure, the approve-another-way sheet, a recheck. */
    data class CoverLocal(
        val error: String? = null,
        val otherWayOpen: Boolean = false,
        val checking: Boolean = false,
        val logCopied: Boolean = false,
    )

    fun cover(shown: Shown): HostCover {
        val host = shown.host ?: return HostCover.None
        val local = shown.local
        return when (val link = shown.link) {
            is LinkState.Pending -> HostCover.Pending(pending(shown, DevicePendingStatus.Waiting, link.approvalCode))
            is LinkState.NeedsPairing ->
                if (link.rejected) HostCover.Pending(pending(shown, DevicePendingStatus.Rejected, null)) else offline(shown, OfflineWhy.NeedsPairing)
            LinkState.PolicyOff -> HostCover.PolicyOff(RemotePolicyOffUiState(hostName = host.name, checking = local.checking))
            is LinkState.Refused -> offline(shown, OfflineWhy.Refused(link.message))
            // The link retries on its own: quiet, then the strip, then the saved chats from 30 s.
            is LinkState.Reconnecting -> when {
                local.error != null -> offline(shown, OfflineWhy.NeedsPairing)
                shown.stage == Stage.Offline -> offline(shown, unreachable(shown, link))
                else -> HostCover.None
            }
            is LinkState.Connected -> HostCover.None
            else -> if (local.error != null) offline(shown, OfflineWhy.NeedsPairing) else HostCover.None
        }
    }

    /**
     * Connect says the computer is offline: the row reads Offline. Otherwise it just isn't
     * answering, and when plain http routes were skipped the reason says how to try them.
     */
    private fun unreachable(shown: Shown, link: LinkState.Reconnecting): OfflineWhy {
        val row = shown.rows.firstOrNull { it.id == shown.host?.hostId }
        if (row?.status == HostStatusWord.Offline) return OfflineWhy.Offline(row.lastSeenLabel)
        val plain = link.plainRoutesOff.takeIf { it.isNotEmpty() }?.let(ConnectCopy::plainRoutesOff)
        return OfflineWhy.CantReach(listOfNotNull(link.detail, plain).joinToString(". ").ifEmpty { null })
    }

    private fun offline(shown: Shown, why: OfflineWhy): HostCover.Offline {
        val host = requireNotNull(shown.host)
        val switchTo = shown.rows.firstOrNull { it.id != host.hostId && !it.archived && it.status == HostStatusWord.Online }
        return HostCover.Offline(
            OfflineHostUiState(
                hostName = host.name,
                why = why,
                switchTo = switchTo,
                // Archive lives in the picker's row menu now, not on this screen.
                chats = OfflineHostChatsUi(
                    hostName = host.name,
                    needsPairing = why == OfflineWhy.NeedsPairing,
                    reconnecting = shown.link is LinkState.Reconnecting,
                    archived = null,
                ),
                logCopied = shown.local.logCopied,
                error = shown.local.error,
            ),
        )
    }

    private fun pending(shown: Shown, status: DevicePendingStatus, code: String?) = DevicePendingUiState(
        status = status,
        hostName = shown.host?.name.orEmpty(),
        deviceName = shown.deviceName,
        approvalCode = code?.filter { !it.isWhitespace() },
        waitingSinceMs = shown.pendingSinceMs.takeIf { status == DevicePendingStatus.Waiting },
        otherWayOpen = shown.local.otherWayOpen && status == DevicePendingStatus.Waiting && code != null,
    )

    /**
     * The connected screen after an add path or a first sign-in. Null when the link needs the
     * user (pairing, policy, refusal): the shell's cover says what to do instead.
     */
    fun paired(shown: Shown, fallbackName: String): PairedUiState? {
        val name = shown.host?.name ?: fallbackName
        return when (val link = shown.link) {
            is LinkState.Connected -> PairedUiState.Connected(name, viewOnly = !link.write)
            is LinkState.Pending -> PairedUiState.Waiting(pending(shown, DevicePendingStatus.Waiting, link.approvalCode))
            is LinkState.NeedsPairing -> if (link.rejected) PairedUiState.Waiting(pending(shown, DevicePendingStatus.Rejected, null)) else null
            LinkState.PolicyOff, is LinkState.Refused -> null
            else -> PairedUiState.Connecting(name)
        }
    }

    /** The strip from 10 to 30 s of reconnecting. [timeLabel] formats the drop time ("9:40"). */
    fun strip(host: SavedHost?, clock: ReconnectClock?, timeLabel: (Long) -> String): ReconnectStripUi? {
        if (host == null || clock == null || clock.hostId != host.hostId || clock.stage != Stage.Strip) return null
        return ReconnectStripUi(hostName = host.name, seconds = (clock.elapsedMs / 1000).toInt(), staleSince = timeLabel(clock.sinceMs))
    }
}

/** The shown host has been reconnecting since [sinceMs] (wall clock) for [elapsedMs]. */
data class ReconnectClock(val hostId: String, val sinceMs: Long, val elapsedMs: Long) {
    val stage: Stage get() = ReconnectEscalation.stage(elapsedMs)
}

/** Text the hosts ViewModel hands to the clipboard or the share sheet. */
object ConnectText {
    const val YOUR_COMPUTER = "your computer"

    /** `addComputer.screen.download` target (`remote-access-copy.ts`). */
    const val DOWNLOAD_URL = "https://usetroupe.dev/download"

    /** `addComputer.server.command` (`remote-access-copy.ts:336`). */
    fun serverCommand(login: String?): String = "troupe-server connect request --for ${login ?: "<your GitHub login>"}"

    /** The headless approval (`DeviceChangesBanner.tsx` copy, `troupe-server devices approve`). */
    fun approveCommand(code: String): String = "troupe-server devices approve --code $code"
}
