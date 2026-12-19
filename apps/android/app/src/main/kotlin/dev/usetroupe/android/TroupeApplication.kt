package dev.usetroupe.android

import android.app.Application

class TroupeApplication : Application() {
    /**
     * The app graph; see [AppContainer]. Built on first use from the main thread (the activity's
     * `onCreate`), not in `onCreate` here: JVM tests start this Application under Robolectric,
     * which has no Android Keystore.
     */
    val container: AppContainer by lazy { AppContainer(this) }
}
