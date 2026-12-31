package dev.usetroupe.android.notifications

import dev.usetroupe.android.core.data.host.AccessLevel
import dev.usetroupe.android.core.data.host.HostRepository
import dev.usetroupe.android.core.data.push.PushSettings
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.platform.ioDispatcher
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.StateFlow

/** [PushNotifications] with what [saved] says this phone may do on a computer. */
internal fun phoneNotifications(
    saved: HostRepository,
    board: NoticeBoard,
    settings: PushSettings,
    transport: PushTransport,
    reach: HostReach,
    hosts: HostsPort,
    sessions: SessionPort,
    foreground: StateFlow<Boolean>,
    scope: CoroutineScope,
    canAskToUnlock: Boolean,
    keepAwake: () -> AutoCloseable,
): PushNotifications = PushNotifications(
    settings = settings,
    board = board,
    transport = transport,
    reach = reach,
    hosts = hosts,
    sessions = sessions,
    foreground = foreground,
    scope = scope,
    canAskToUnlock = canAskToUnlock,
    background = ioDispatcher.limitedParallelism(1),
    viewOnly = { saved.loadCredential(it)?.access == AccessLevel.VIEW_ONLY },
    keepAwake = keepAwake,
)
