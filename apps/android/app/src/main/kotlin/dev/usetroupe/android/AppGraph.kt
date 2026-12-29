package dev.usetroupe.android

import android.os.Build
import dev.usetroupe.android.connect.SignInPort
import dev.usetroupe.android.core.data.domain.OfflineChats
import dev.usetroupe.android.core.data.session.AppearanceSettings
import dev.usetroupe.android.core.data.session.ConnectionSettings
import dev.usetroupe.android.core.data.session.DictationSettings
import dev.usetroupe.android.core.data.session.InMemoryAppearanceSettings
import dev.usetroupe.android.core.data.session.InMemoryDictationSettings
import dev.usetroupe.android.core.data.session.InMemoryLaunchPicksStore
import dev.usetroupe.android.core.data.session.InMemoryModelUsesStore
import dev.usetroupe.android.core.data.session.LaunchPicksStore
import dev.usetroupe.android.core.data.session.ModelUsesStore
import dev.usetroupe.android.drafts.DraftKeeper
import dev.usetroupe.android.hosts.HostsPort
import dev.usetroupe.android.nav.LastPlaceStore
import dev.usetroupe.android.notifications.Notifications
import dev.usetroupe.android.session.SessionPort
import dev.usetroupe.android.terminal.InMemoryTerminalNotes
import dev.usetroupe.android.terminal.TerminalNotes
import dev.usetroupe.android.terminal.TerminalPort
import dev.usetroupe.android.ui.ReplyMediaLoader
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
    val settings: ConnectionSettings

    /** Connect sign-in pages to open in a Custom Tab. */
    val signInUrls: Flow<String>
    val appState: LastPlaceStore

    /** Chats cached on this device, for the offline host screen. */
    val offlineChats: OfflineChats get() = OfflineChats.None

    /** Each computer's terminals for the Terminal tab; the benchmark graphs have none. */
    val terminals: TerminalPort get() = TerminalPort.None

    /** Terminal names, typed commands and snapshots kept on this phone. */
    val terminalNotes: TerminalNotes get() = InMemoryTerminalNotes()

    /** Keeps unsent messages while the app is closed; the benchmark graphs keep none. */
    val drafts: DraftKeeper? get() = null

    /** Pictures and videos of the chats; without it each window has its own. */
    val media: ReplyMediaLoader? get() = null

    /** Light or dark, from Preferences. */
    val appearance: AppearanceSettings get() = DefaultAppearance

    /** The language the user dictates in. */
    val dictation: DictationSettings get() = DefaultDictation

    /** Messages from the computers while the app is closed; the benchmark graphs have none. */
    val notifications: Notifications get() = Notifications.None

    /** The agent, model, effort and mode last picked in each project. */
    val launchPicks: LaunchPicksStore get() = InMemoryLaunchPicksStore()

    /** The models chats last ran with, and what they were set to. */
    val modelUses: ModelUsesStore get() = InMemoryModelUsesStore()

    /** The name this phone gives a computer when it pairs (connect-relay §1.3), at most 80 characters. */
    val deviceName: String get() = (Build.MODEL ?: "Android").take(80)
}

/** The benchmark graphs keep the default dark theme. */
private val DefaultAppearance = InMemoryAppearanceSettings()
private val DefaultDictation = InMemoryDictationSettings()
