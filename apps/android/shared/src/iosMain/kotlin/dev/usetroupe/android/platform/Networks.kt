package dev.usetroupe.android.platform

import dev.usetroupe.android.core.data.session.AppNetworkMonitor
import dev.usetroupe.android.core.data.session.NetworkMonitor
import kotlinx.cinterop.toKString
import platform.Network.nw_interface_get_name
import platform.Network.nw_path_enumerate_interfaces
import platform.Network.nw_path_get_status
import platform.Network.nw_path_monitor_create
import platform.Network.nw_path_monitor_set_queue
import platform.Network.nw_path_monitor_set_update_handler
import platform.Network.nw_path_monitor_start
import platform.Network.nw_path_monitor_t
import platform.Network.nw_path_status_satisfied
import platform.darwin.DISPATCH_TIME_NOW
import platform.darwin.dispatch_queue_create
import platform.darwin.dispatch_semaphore_create
import platform.darwin.dispatch_semaphore_signal
import platform.darwin.dispatch_semaphore_wait
import platform.darwin.dispatch_time

/** Follows the way out of this phone for as long as the process. The key of a network is the names of its interfaces, the one in use first. */
internal fun pathMonitor(): NetworkMonitor {
    // Not offline: without an answer the app tries.
    val networks = AppNetworkMonitor("unknown")
    val answered = dispatch_semaphore_create(0)
    val monitor = nw_path_monitor_create()
    nw_path_monitor_set_update_handler(monitor) { path ->
        val names = mutableListOf<String>()
        nw_path_enumerate_interfaces(path) { way ->
            nw_interface_get_name(way)?.toKString()?.let(names::add)
            true
        }
        networks.setNetwork(if (nw_path_get_status(path) == nw_path_status_satisfied) names.joinToString("+") else null)
        dispatch_semaphore_signal(answered)
    }
    nw_path_monitor_set_queue(monitor, dispatch_queue_create("dev.usetroupe.ios.network", null))
    nw_path_monitor_start(monitor)
    // The first answer is there at once. Later it would look like another network, and drop the connections just begun.
    dispatch_semaphore_wait(answered, dispatch_time(DISPATCH_TIME_NOW, 100_000_000))
    return PathMonitor(monitor, networks)
}

/** Holds [monitor], which nothing says that Network.framework does. */
private class PathMonitor(@Suppress("unused") private val monitor: nw_path_monitor_t, networks: NetworkMonitor) : NetworkMonitor by networks
