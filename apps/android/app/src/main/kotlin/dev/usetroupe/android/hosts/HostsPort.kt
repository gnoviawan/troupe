package dev.usetroupe.android.hosts

import dev.usetroupe.android.core.data.host.SavedHost
import dev.usetroupe.android.feature.hosts.HostsLogic.AddHostInput
import kotlinx.coroutines.flow.StateFlow

/** What `GET /v1/fleet` last said, beside the saved hosts it was merged into. */
data class FleetSnapshot(
    val online: Map<String, Boolean> = emptyMap(),
    val loading: Boolean = false,
    val error: String? = null,
)

/** The Connect account this device is signed in to, if any. */
data class Account(val signedIn: Boolean, val login: String? = null)

/** The result of asking to open a host. */
sealed interface OpenHostResult {
    /** The session manager is connecting (or already connected). */
    data object Started : OpenHostResult

    /** Nothing this device holds lets it in: pair with a QR code, or sign in. */
    data class NeedsPairing(val message: String) : OpenHostResult

    data class Failed(val message: String) : OpenHostResult
}

/**
 * The saved hosts, the Connect fleet and the ways a host gets enrolled, as the hosts and shell
 * ViewModels use them. Production is [HostsController]; tests use a fake.
 */
interface HostsPort {
    /** Every saved host (archived included), or null before the first read. */
    val hosts: StateFlow<List<SavedHost>?>
    val fleet: StateFlow<FleetSnapshot>
    val account: StateFlow<Account>

    suspend fun refreshFleet()

    /**
     * Shows [hostId] and keeps it connected. A host without a credential is enrolled with a
     * Connect grant when signed in and the host is in the fleet; otherwise it needs pairing.
     */
    suspend fun open(hostId: String): OpenHostResult

    /** Saves the host a pairing link names and enrolls over its route. */
    suspend fun pair(link: AddHostInput.PairingLink): OpenHostResult

    /** A pairing code typed with the host's address; the host must already be pinned (fleet). */
    suspend fun pairWithCode(address: String, code: String): OpenHostResult

    /** A bare address: `/health` names the host; a Connect grant enrolls it when possible. */
    suspend fun openAddress(url: String): OpenHostResult

    suspend fun rename(hostId: String, name: String): Boolean

    suspend fun setArchived(hostId: String, archived: Boolean): Boolean

    suspend fun remove(hostId: String): Boolean

    /**
     * This phone was removed on [hostId] itself (its Devices page), and the computer stays saved here:
     * ends the notifications from it.
     */
    suspend fun leave(hostId: String) = Unit

    suspend fun signOut()
}
