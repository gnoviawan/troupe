package dev.usetroupe.android.notifications

import android.content.Context
import android.os.Build
import dev.usetroupe.android.core.data.host.AccessLevel
import dev.usetroupe.android.core.data.host.HostRepository
import dev.usetroupe.android.core.data.push.PushSettings
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.StateFlow

/** [PushNotifications] with what only this phone knows: its board, its wake lock and what [saved] says it may do on a computer. */
internal fun phoneNotifications(
    phone: Context,
    saved: HostRepository,
    settings: PushSettings,
    transport: PushTransport,
    reach: HostReach,
    hosts: HostsPort,
    sessions: SessionPort,
    foreground: StateFlow<Boolean>,
    scope: CoroutineScope,
): PushNotifications = PushNotifications(
    settings = settings,
    board = AndroidNoticeBoard(phone),
    transport = transport,
    reach = reach,
    hosts = hosts,
    sessions = sessions,
    foreground = foreground,
    scope = scope,
    canAskToUnlock = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S,
    background = Dispatchers.IO.limitedParallelism(1),
    viewOnly = { saved.loadCredential(it)?.access == AccessLevel.VIEW_ONLY },
    keepAwake = { KeepAwake(phone) },
)
