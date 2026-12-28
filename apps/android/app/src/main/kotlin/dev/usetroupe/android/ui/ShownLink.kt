package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.feature.hosts.ReconnectEscalation
import dev.usetroupe.android.feature.hosts.ReconnectEscalation.Stage
import dev.usetroupe.android.feature.projects.shell.HostLink
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.session.LinkState
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.emitAll
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.transformLatest

/**
 * The link to the shown host. While it is reconnecting, [stage] is how far that has come and
 * [since] when the host went away, null when this app has not reached it yet.
 */
data class ShownLink(val link: LinkState?, val stage: Stage? = null, val since: Long? = null)

/**
 * The clock of a dropped link. Every collection counts from its own start, so the app collects it
 * once, in [dev.usetroupe.android.session.SessionPort.shownLink].
 */
@OptIn(ExperimentalCoroutinesApi::class)
internal fun followLink(links: Flow<Map<String, LinkState>>, activeHostId: Flow<String?>, clock: () -> Long): Flow<ShownLink> = flow {
    var reached: String? = null
    emitAll(
        combine(links, activeHostId) { links, id -> id to links[id] }
            .distinctUntilChanged { a, b -> a.first == b.first && a.second?.javaClass == b.second?.javaClass }
            .transformLatest { (id, link) ->
                if (link is LinkState.Connected) reached = id
                if (link !is LinkState.Reconnecting) {
                    emit(ShownLink(link))
                    return@transformLatest
                }
                val since = if (reached == id) clock() else null
                emit(ShownLink(link, Stage.Quiet, since))
                delay(ReconnectEscalation.SAID_AFTER_MS)
                emit(ShownLink(link, Stage.Reconnecting, since))
                delay(ReconnectEscalation.OFFLINE_AFTER_MS - ReconnectEscalation.SAID_AFTER_MS)
                emit(ShownLink(link, Stage.Offline, since))
            },
    )
}

/** The link as the header says it. A drop of less than a second is not said. */
internal fun ShownLink.inHeader(host: SavedHost?, nowMs: Long): HostLink = when (link) {
    // No session yet: the app is about to open one.
    null, LinkState.Connecting -> HostLink(ScopeLink.Connecting)
    is LinkState.Connected -> HostLink(ScopeLink.Online)
    is LinkState.Reconnecting -> when {
        stage == Stage.Offline -> offlineSince(since ?: host?.lastSeenAt, nowMs)
        since == null -> HostLink(ScopeLink.Connecting)
        stage == Stage.Quiet -> HostLink(ScopeLink.Online)
        else -> HostLink(ScopeLink.Reconnecting)
    }
    LinkState.Offline -> offlineSince(host?.lastSeenAt, nowMs)
    LinkState.PolicyOff -> HostLink(ScopeLink.NotAllowed)
    is LinkState.Pending, is LinkState.NeedsPairing, is LinkState.Refused -> HostLink(ScopeLink.NeedsYou)
}

private fun offlineSince(since: Long?, nowMs: Long) =
    HostLink(ScopeLink.Offline, since?.takeIf { it > 0 }?.let { sinceLabel(it, nowMs) })

/** "14:02" today, "yesterday", else "12 Dec", in the phone's zone and clock. */
internal fun sinceLabel(since: Long, nowMs: Long, zone: ZoneId = ZoneId.systemDefault(), locale: Locale = Locale.getDefault()): String {
    val then = Instant.ofEpochMilli(since).atZone(zone)
    val today = Instant.ofEpochMilli(nowMs).atZone(zone).toLocalDate()
    return when (then.toLocalDate()) {
        today -> DateTimeFormatter.ofLocalizedTime(FormatStyle.SHORT).withLocale(locale).format(then)
        today.minusDays(1) -> "yesterday"
        else -> DateTimeFormatter.ofPattern("d MMM", locale).format(then)
    }
}
