package dev.usetroupe.android.platform

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import dev.usetroupe.android.core.data.crypto.HostKeyManager
import dev.usetroupe.android.core.data.crypto.SecretCipher
import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.identity.InstallIdStore
import dev.usetroupe.android.core.data.session.ConnectSessionStore
import dev.usetroupe.android.core.data.session.ForegroundSignal
import dev.usetroupe.android.core.data.session.NetworkMonitor
import dev.usetroupe.android.core.net.connect.HttpTransport
import dev.usetroupe.android.core.net.ws.SocketFactory
import dev.usetroupe.android.notifications.NoticeBoard
import dev.usetroupe.android.notifications.PushTransport
import dev.usetroupe.android.ui.AboutThisPhone
import dev.usetroupe.android.ui.SignInCallback
import dev.usetroupe.android.ui.VideoReader
import dev.usetroupe.android.ui.WebMedia
import okio.Path

/**
 * What the app is built on and every phone does in its own way: one for the whole process, made by
 * the shell and handed to [dev.usetroupe.android.AppContainer] and [dev.usetroupe.android.nav.AppRoot].
 * What needs the window on screen is in [Phone].
 */
interface PhoneServices {
    /** This phone and this build, for Settings; its name is also what a computer calls it. */
    val about: AboutThisPhone

    val database: TroupeDb

    /** Seals what may never lie readable on the disk. */
    val secrets: SecretCipher

    /** This phone's own key for each computer. */
    val hostKeys: HostKeyManager
    val installIds: InstallIdStore
    val connectSessions: ConnectSessionStore

    /** The small store called [name], the same one at each call. */
    fun preferences(name: String): DataStore<Preferences>

    /** A folder of the app's own that is not copied to another phone. */
    val privateFolder: Path

    /** The app is on screen. */
    val foreground: ForegroundSignal
    val networks: NetworkMonitor
    val sockets: SocketFactory
    val http: HttpTransport

    /** Messages from the computers while the app is closed, and where they show. */
    val push: PushTransport
    val board: NoticeBoard

    /** This app can receive them at all. Without it Settings has no page for them. */
    val notifies: Boolean get() = true

    /** A button on a notification can wait for the phone's unlock. */
    val canAskToUnlock: Boolean

    /** Keeps a sleeping phone awake until it is closed, or for as long as one message may take. */
    fun keepAwake(): AutoCloseable

    val webMedia: WebMedia
    val videoReader: VideoReader
    val signInCallback: SignInCallback

    /** The language the user dictates in, by name: [picked] or the phone's own. Null when the phone cannot listen. */
    fun dictationLanguageName(picked: String?): String?
}
