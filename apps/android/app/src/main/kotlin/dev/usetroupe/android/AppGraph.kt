package dev.usetroupe.android

import dev.usetroupe.android.connect.SignInPort
import dev.usetroupe.android.core.data.domain.OfflineChats
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.nav.LastPlaceStore
import dev.usetroupe.android.session.SessionPort
import kotlinx.coroutines.flow.Flow

/**
 * What [MainActivity] builds its screen models from. [AppContainer] is the shipped graph; the
 * benchmark build types swap in an in-app host instead (`createAppGraph` in `src/liveHost` and
 * `src/fakeHost`, picked per build type in `app/build.gradle.kts`).
 */
interface AppGraph {
    val hosts: HostsPort
    val sessions: SessionPort
    val signIn: SignInPort

    /** Connect sign-in pages to open in a Custom Tab. */
    val signInUrls: Flow<String>
    val appState: LastPlaceStore

    /** Chats cached on this device, for the offline host screen. */
    val offlineChats: OfflineChats get() = OfflineChats.None
}
