package dev.usetroupe.android

import android.app.Application
import android.util.Log
import dev.usetroupe.android.core.net.log.ConnectionLog
import dev.usetroupe.android.platform.AndroidPhoneServices
import dev.usetroupe.android.platform.PhoneServices

class TroupeApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        ConnectionLog.sink = { line -> Log.i(ConnectionLog.TAG, line) }
    }

    internal val phone: PhoneServices by lazy { AndroidPhoneServices(this) }

    /**
     * The app graph; see [AppGraph]. Built on first use from the main thread (the activity's
     * `onCreate`), not in `onCreate` here: JVM tests start this Application under Robolectric,
     * which has no Android Keystore.
     */
    val container: AppGraph by lazy { createAppGraph(phone) }
}
