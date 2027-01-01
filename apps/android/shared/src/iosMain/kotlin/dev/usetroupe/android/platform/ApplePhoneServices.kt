package dev.usetroupe.android.platform

import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import dev.usetroupe.android.core.data.appDataDirectory
import dev.usetroupe.android.core.data.crypto.KeychainHostKeys
import dev.usetroupe.android.core.data.crypto.KeychainSecretCipher
import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.db.open
import dev.usetroupe.android.core.data.identity.InstallIdStore
import dev.usetroupe.android.core.data.session.AppForegroundSignal
import dev.usetroupe.android.core.data.session.ConnectSessionStore
import dev.usetroupe.android.core.data.session.TroupeDataStores
import dev.usetroupe.android.core.data.session.create
import dev.usetroupe.android.core.net.connect.NsUrlSessionTransport
import dev.usetroupe.android.core.net.ws.NsUrlSessionSocketFactory
import dev.usetroupe.android.notifications.NoNotices
import dev.usetroupe.android.notifications.NoPush
import dev.usetroupe.android.ui.AboutThisPhone
import dev.usetroupe.android.ui.AssetVideoReader
import dev.usetroupe.android.ui.LoopbackCallback
import dev.usetroupe.android.ui.UrlSessionWebMedia
import okio.Path
import okio.Path.Companion.toPath
import platform.Foundation.NSBundle
import platform.UIKit.UIApplication
import platform.UIKit.UIBackgroundTaskInvalid
import platform.UIKit.UIDevice

/** [PhoneServices] on an iPhone, for as long as the process. */
internal class ApplePhoneServices : PhoneServices {
    override val about = UIDevice.currentDevice.let { phone ->
        AboutThisPhone(
            // At most 80 characters, which is what a computer keeps of it (connect-relay §1.3).
            deviceName = phone.name.take(80),
            version = info("CFBundleShortVersionString"),
            build = info("CFBundleVersion"),
            os = "iOS ${phone.systemVersion}",
        )
    }

    override val database by lazy { TroupeDb.open() }
    override val secrets by lazy { KeychainSecretCipher() }
    override val hostKeys by lazy { KeychainHostKeys() }
    override val installIds by lazy { InstallIdStore.create() }
    override val connectSessions by lazy { ConnectSessionStore.create() }

    override fun preferences(name: String): DataStore<Preferences> = TroupeDataStores.preferences(name)

    override val privateFolder: Path by lazy { appDataDirectory().toPath() }

    override val foreground = AppForegroundSignal()
    override val networks by lazy { pathMonitor() }
    override val sockets by lazy { NsUrlSessionSocketFactory() }
    override val http by lazy { NsUrlSessionTransport() }

    override val push = NoPush
    override val board = NoNotices
    override val notifies = false
    override val canAskToUnlock = false

    override fun keepAwake(): AutoCloseable = BackgroundTime()

    override val webMedia by lazy { UrlSessionWebMedia() }
    override val videoReader by lazy { AssetVideoReader(webMedia) }
    override val signInCallback by lazy { LoopbackCallback() }

    override fun dictationLanguageName(picked: String?): String? =
        dev.usetroupe.android.feature.chat.composer.dictationLanguageName(picked)

    private fun info(key: String): String = NSBundle.mainBundle.objectForInfoDictionaryKey(key) as? String ?: ""
}

/** Asks iOS to let the app run on for a while after it left the screen. */
internal class BackgroundTime : AutoCloseable {
    private val app = UIApplication.sharedApplication
    private var task = UIBackgroundTaskInvalid

    init {
        task = app.beginBackgroundTaskWithExpirationHandler(::close)
    }

    override fun close() {
        if (task == UIBackgroundTaskInvalid) return
        app.endBackgroundTask(task)
        task = UIBackgroundTaskInvalid
    }
}
