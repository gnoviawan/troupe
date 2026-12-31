package dev.usetroupe.android.ui

import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.core.design.PhoneClock
import dev.usetroupe.android.core.model.platform.Locale
import dev.usetroupe.android.core.model.platform.clockTime
import dev.usetroupe.android.core.model.platform.defaultLocale
import dev.usetroupe.android.core.model.platform.formatted
import dev.usetroupe.android.core.model.platform.localTime
import dev.usetroupe.android.feature.hosts.ReconnectEscalation
import dev.usetroupe.android.feature.hosts.ReconnectEscalation.Stage
import dev.usetroupe.android.feature.projects.shell.HostLink
import dev.usetroupe.android.feature.projects.shell.ScopeLink
import dev.usetroupe.android.session.LinkState
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.runningFold
import kotlinx.coroutines.flow.transformLatest
import kotlinx.datetime.DateTimeUnit
import kotlinx.datetime.TimeZone
import kotlinx.datetime.minus

/**
 * The link to the shown host. While it is reconnecting, [stage] is how far that has come and
 * [since] when the host went away, null when this app has not reached it yet.
 */
data class ShownLink(val link: LinkState?, val stage: Stage? = null, val since: Long? = null)

/**
 * One computer since the app started: its [link], when it went away after the app had reached it
 * ([leftAt]), and where the count of its retries starts ([countFrom]).
 */
private data class LinkPast(val link: LinkState, val leftAt: Long?, val countFrom: Long?)

private data class LinkPasts(val onScreen: Boolean = false, val hosts: Map<String, LinkPast> = emptyMap()) {
    fun next(links: Map<String, LinkState>, onScreen: Boolean, now: Long): LinkPasts {
        val cameBack = onScreen && !this.onScreen
        return LinkPasts(
            onScreen,
            links.mapValues { (hostId, link) ->
                val past = hosts[hostId]
                LinkPast(
                    link = link,
                    leftAt = when {
                        link is LinkState.Connected -> null
                        past?.link is LinkState.Connected -> now
                        else -> past?.leftAt
                    },
                    countFrom = when {
                        link !is LinkState.Reconnecting -> null
                        cameBack -> now
                        else -> past?.countFrom ?: now
                    },
                )
            },
        )
    }
}

/**
 * The link to the shown host and the count of its drop. Each host has its own count, also while
 * another is shown. It runs only while the app is [onScreen] and starts again on return: a phone in
 * a pocket often has no network, so the time there says nothing about the computer.
 *
 * Every collection keeps its own past, so the app collects this once, in
 * [dev.usetroupe.android.session.SessionPort.shownLink].
 */
@OptIn(ExperimentalCoroutinesApi::class)
internal fun followLink(
    links: Flow<Map<String, LinkState>>,
    activeHostId: Flow<String?>,
    onScreen: Flow<Boolean>,
    clock: () -> Long,
): Flow<ShownLink> {
    val pasts = combine(links, onScreen, ::Pair)
        .runningFold(LinkPasts()) { pasts, (links, onScreen) -> pasts.next(links, onScreen, clock()) }
        .drop(1)
    return combine(pasts, activeHostId) { pasts, id -> id?.let { pasts.hosts[it] } to pasts.onScreen }
        // A new attempt of the same drop is no news.
        .distinctUntilChanged { (a, wasOnScreen), (b, isOnScreen) ->
            a?.link?.let { it::class } == b?.link?.let { it::class } && a?.leftAt == b?.leftAt && a?.countFrom == b?.countFrom && wasOnScreen == isOnScreen
        }
        .transformLatest { (host, onScreen) ->
            val countFrom = host?.countFrom
            if (host == null || countFrom == null) {
                emit(ShownLink(host?.link))
                return@transformLatest
            }
            if (!onScreen) {
                emit(ShownLink(host.link, Stage.Quiet, host.leftAt))
                return@transformLatest
            }
            val gone = (clock() - countFrom).coerceAtLeast(0)
            if (gone < ReconnectEscalation.SAID_AFTER_MS) {
                emit(ShownLink(host.link, Stage.Quiet, host.leftAt))
                delay(ReconnectEscalation.SAID_AFTER_MS - gone)
            }
            if (gone < ReconnectEscalation.OFFLINE_AFTER_MS) {
                emit(ShownLink(host.link, Stage.Reconnecting, host.leftAt))
                delay(ReconnectEscalation.OFFLINE_AFTER_MS - maxOf(gone, ReconnectEscalation.SAID_AFTER_MS))
            }
            emit(ShownLink(host.link, Stage.Offline, host.leftAt))
        }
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
internal fun sinceLabel(since: Long, nowMs: Long, zone: TimeZone = TimeZone.currentSystemDefault(), locale: Locale = defaultLocale()): String {
    val then = localTime(since, zone)
    val today = localTime(nowMs, zone).date
    return when (then.date) {
        today -> then.clockTime(PhoneClock.hours24.value, locale)
        today.minus(1, DateTimeUnit.DAY) -> "yesterday"
        else -> then.formatted("d MMM", locale)
    }
}
