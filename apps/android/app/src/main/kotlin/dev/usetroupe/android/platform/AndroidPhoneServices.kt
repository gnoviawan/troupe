package dev.usetroupe.android.platform

import android.content.Context
import android.os.Build
import androidx.datastore.core.DataStore
import androidx.datastore.preferences.core.Preferences
import dev.usetroupe.android.BuildConfig
import dev.usetroupe.android.core.data.crypto.AesGcmSecretCipher
import dev.usetroupe.android.core.data.crypto.AndroidKeystoreSecretKeys
import dev.usetroupe.android.core.data.crypto.KeystoreHostKeys
import dev.usetroupe.android.core.data.db.TroupeDb
import dev.usetroupe.android.core.data.db.open
import dev.usetroupe.android.core.data.identity.InstallIdStore
import dev.usetroupe.android.core.data.identity.create
import dev.usetroupe.android.core.data.session.ConnectSessionStore
import dev.usetroupe.android.core.data.session.ConnectivityNetworkMonitor
import dev.usetroupe.android.core.data.session.ProcessForegroundSignal
import dev.usetroupe.android.core.data.session.TroupeDataStores
import dev.usetroupe.android.core.data.session.create
import dev.usetroupe.android.core.net.connect.OkHttpTransport
import dev.usetroupe.android.core.net.ws.OkHttpSocketFactory
import dev.usetroupe.android.notifications.AndroidNoticeBoard
import dev.usetroupe.android.notifications.KeepAwake
import dev.usetroupe.android.notifications.UnifiedPushTransport
import dev.usetroupe.android.ui.AboutThisPhone
import dev.usetroupe.android.ui.LoopbackCallback
import dev.usetroupe.android.ui.OkHttpWebMedia
import dev.usetroupe.android.ui.RetrieverVideoReader
import java.util.concurrent.TimeUnit
import okhttp3.OkHttpClient
import okio.Path
import okio.Path.Companion.toOkioPath

/**
 * [PhoneServices] on Android. Each is made when it is first asked for: a benchmark build asks for few.
 * The network callback and the process lifecycle observer are registered here and nowhere else.
 */
internal class AndroidPhoneServices(context: Context) : PhoneServices {
    private val app = context.applicationContext
    private val client by lazy { OkHttpClient.Builder().connectTimeout(10, TimeUnit.SECONDS).build() }

    override val about = AboutThisPhone(
        // At most 80 characters, which is what a computer keeps of it (connect-relay §1.3).
        deviceName = (Build.MODEL ?: "Android").take(80),
        version = BuildConfig.VERSION_NAME,
        build = BuildConfig.VERSION_CODE.toString(),
        os = "Android ${Build.VERSION.RELEASE}",
    )

    override val database by lazy { TroupeDb.open(app) }
    override val secrets by lazy { AesGcmSecretCipher(AndroidKeystoreSecretKeys()) }
    override val hostKeys by lazy { KeystoreHostKeys() }
    override val installIds by lazy { InstallIdStore.create(app) }
    override val connectSessions by lazy { ConnectSessionStore.create(app) }

    override fun preferences(name: String): DataStore<Preferences> = TroupeDataStores.preferences(app, name)

    override val privateFolder: Path get() = app.noBackupFilesDir.toOkioPath()

    override val foreground by lazy { ProcessForegroundSignal() }
    override val networks by lazy { ConnectivityNetworkMonitor(app).also { it.start() } }
    override val sockets by lazy { OkHttpSocketFactory(client) }
    override val http by lazy { OkHttpTransport(client) }

    override val push by lazy { UnifiedPushTransport(app) }
    override val board by lazy { AndroidNoticeBoard(app) }
    override val canAskToUnlock get() = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S

    override fun keepAwake(): AutoCloseable = KeepAwake(app)

    override val webMedia get() = OkHttpWebMedia
    override val videoReader get() = RetrieverVideoReader
    override val signInCallback by lazy { LoopbackCallback() }

    override fun dictationLanguageName(picked: String?): String? =
        dev.usetroupe.android.feature.chat.composer.dictationLanguageName(app, picked)
}
