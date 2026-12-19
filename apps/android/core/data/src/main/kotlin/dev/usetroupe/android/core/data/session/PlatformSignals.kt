package dev.usetroupe.android.core.data.session

import android.Manifest
import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import androidx.annotation.RequiresPermission
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Whether the app is visible. The session manager sends `background`/`foreground` on changes. */
interface ForegroundSignal {
    val foreground: StateFlow<Boolean>
}

/** The default network's key, `null` with no network. A change re-races every started host. */
interface NetworkMonitor {
    val network: StateFlow<String?>
}

/**
 * [ForegroundSignal] over [ProcessLifecycleOwner]: started = foreground (`ON_START`/`ON_STOP`,
 * which the owner already debounces across configuration changes). Construct on the main thread.
 */
class ProcessForegroundSignal(lifecycle: Lifecycle = ProcessLifecycleOwner.get().lifecycle) : ForegroundSignal {
    private val state = MutableStateFlow(lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED))
    override val foreground: StateFlow<Boolean> = state.asStateFlow()

    init {
        lifecycle.addObserver(
            object : DefaultLifecycleObserver {
                override fun onStart(owner: LifecycleOwner) {
                    state.value = true
                }

                override fun onStop(owner: LifecycleOwner) {
                    state.value = false
                }
            },
        )
    }
}

/**
 * [NetworkMonitor] over `ConnectivityManager.registerDefaultNetworkCallback`. The key is the
 * default [Network]'s `networkHandle` (connect-relay §3.2 step 7: hints are keyed by the
 * Android network id, which replaces the browser's online/offline epoch).
 *
 * Call [start] once; the app manifest must declare `ACCESS_NETWORK_STATE`.
 */
class ConnectivityNetworkMonitor(context: Context) : NetworkMonitor {
    private val connectivity = context.getSystemService(ConnectivityManager::class.java)
    private val state = MutableStateFlow<String?>(null)
    override val network: StateFlow<String?> = state.asStateFlow()

    private val callback = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            state.value = keyOf(network)
        }

        override fun onLost(network: Network) {
            if (state.value == keyOf(network)) state.value = null
        }
    }

    @RequiresPermission(Manifest.permission.ACCESS_NETWORK_STATE)
    fun start() {
        val manager = connectivity ?: return
        state.value = manager.activeNetwork?.let(::keyOf)
        manager.registerDefaultNetworkCallback(callback)
    }

    /** Stops listening. */
    fun close() {
        runCatching { connectivity?.unregisterNetworkCallback(callback) }
    }

    companion object {
        fun keyOf(network: Network): String = network.networkHandle.toString()
    }
}
