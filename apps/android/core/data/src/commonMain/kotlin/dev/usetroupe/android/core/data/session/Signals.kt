package dev.usetroupe.android.core.data.session

import kotlinx.coroutines.flow.StateFlow

/**
 * Whether the app is visible. The session manager sends `background`/`foreground` on changes.
 * Android: `ProcessForegroundSignal`; iOS: `AppForegroundSignal`, which the app drives.
 */
interface ForegroundSignal {
    val foreground: StateFlow<Boolean>
}

/**
 * The default network's key, `null` with no network. A change re-races every started host.
 * Android: `ConnectivityNetworkMonitor`; iOS: `AppNetworkMonitor`, which the app drives.
 */
interface NetworkMonitor {
    val network: StateFlow<String?>
}
