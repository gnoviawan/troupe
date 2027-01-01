package dev.usetroupe.android

import android.app.Application
import dev.usetroupe.android.core.data.session.TroupeDataStores
import dev.usetroupe.android.updates.AndroidPhone
import dev.usetroupe.android.updates.AppUpdates
import dev.usetroupe.android.updates.ReleaseFeed
import dev.usetroupe.android.updates.UpdateFiles
import dev.usetroupe.android.updates.UpdateMemory
import dev.usetroupe.android.updates.Updater
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob

/** The staging build, which has a feed when it is the nightly. [unfinished]: something the person typed is still on its way. */
internal fun createAppUpdates(app: Application, unfinished: () -> Boolean): AppUpdates {
    if (BuildConfig.UPDATE_FEED.isEmpty()) return AppUpdates.None
    return Updater(
        feed = ReleaseFeed(BuildConfig.UPDATE_FEED),
        phone = AndroidPhone(app, unfinished),
        memory = UpdateMemory(TroupeDataStores.preferences(app, "updates")),
        files = UpdateFiles(File(app.cacheDir, "update")),
        scope = CoroutineScope(SupervisorJob() + Dispatchers.Main),
    )
}
