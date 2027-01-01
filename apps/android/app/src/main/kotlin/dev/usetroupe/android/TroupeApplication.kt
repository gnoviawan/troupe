package dev.usetroupe.android

import android.app.Application
import android.util.Log
import dev.usetroupe.android.core.net.log.ConnectionLog
import dev.usetroupe.android.updates.AppUpdates

class TroupeApplication : Application() {
    override fun onCreate() {
        super.onCreate()
        ConnectionLog.sink = { line -> Log.i(ConnectionLog.TAG, line) }
        updates.start()
    }

    /**
     * The app graph; see [AppGraph]. Built on first use from the main thread (the activity's
     * `onCreate`), not in `onCreate` here: JVM tests start this Application under Robolectric,
     * which has no Android Keystore.
     */
    val container: AppGraph get() = graph.value

    private val graph = lazy { createAppGraph(this) }

    /** Without the graph nothing of the person's is on its way: what the disk has waits for the next start. */
    val updates: AppUpdates by lazy { createAppUpdates(this) { graph.isInitialized() && container.drafts?.unfinished == true } }
}
