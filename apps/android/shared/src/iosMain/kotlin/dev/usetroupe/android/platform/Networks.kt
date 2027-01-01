package dev.usetroupe.android.platform

import dev.usetroupe.android.core.data.session.AppNetworkMonitor
import dev.usetroupe.android.core.data.session.NETWORK_UNKNOWN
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
import platform.darwin.dispatch_queue_create

/** Follows the way out of this phone for as long as the process. The key of a network is the names of its interfaces, the one in use first. */
internal fun pathMonitor(): NetworkMonitor {
    val networks = AppNetworkMonitor(NETWORK_UNKNOWN)
    val monitor = nw_path_monitor_create()
    nw_path_monitor_set_update_handler(monitor) { path ->
        val names = mutableListOf<String>()
        nw_path_enumerate_interfaces(path) { way ->
            nw_interface_get_name(way)?.toKString()?.let(names::add)
            true
        }
        networks.setNetwork(if (nw_path_get_status(path) == nw_path_status_satisfied) names.joinToString("+") else null)
    }
    nw_path_monitor_set_queue(monitor, dispatch_queue_create("dev.usetroupe.ios.network", null))
    nw_path_monitor_start(monitor)
    return PathMonitor(monitor, networks)
}

/** Holds [monitor], which nothing says that Network.framework does. */
private class PathMonitor(@Suppress("unused") private val monitor: nw_path_monitor_t, networks: NetworkMonitor) : NetworkMonitor by networks
