package dev.usetroupe.android.core.data.session

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** [ForegroundSignal] the iOS app sets from its scene phase. Starts in the foreground. */
class AppForegroundSignal(foreground: Boolean = true) : ForegroundSignal {
    private val state = MutableStateFlow(foreground)
    override val foreground: StateFlow<Boolean> = state.asStateFlow()

    fun setForeground(foreground: Boolean) {
        state.value = foreground
    }
}

/** [NetworkMonitor] the iOS app sets from its path monitor: one key per network, null offline. */
class AppNetworkMonitor(network: String? = null) : NetworkMonitor {
    private val state = MutableStateFlow(network)
    override val network: StateFlow<String?> = state.asStateFlow()

    fun setNetwork(network: String?) {
        state.value = network
    }
}
